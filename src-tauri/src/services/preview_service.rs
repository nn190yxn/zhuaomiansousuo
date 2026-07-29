use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Seek},
    path::{Component, Path},
    sync::{Arc, Mutex},
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use quick_xml::{events::Event, Reader};
use uuid::Uuid;
use zip::{result::ZipError, ZipArchive};

use crate::{
    database::Database,
    domain::{
        error::{DomainError, ErrorCode},
        models::{
            PreviewContent, PreviewLimitReason, PreviewSection, PreviewSession, PreviewViewport,
        },
    },
    repositories::DocumentRepository,
};

use super::{ShellService, WindowsPreviewHost};

pub(crate) const COMPARABLE_TEXT_LIMIT: u64 = 2 * 1024 * 1024;
const TEXT_LIMIT: u64 = COMPARABLE_TEXT_LIMIT;
const IMAGE_LIMIT: u64 = 20 * 1024 * 1024;
const PDF_LIMIT: u64 = 30 * 1024 * 1024;
const OFFICE_LIMIT: u64 = 20 * 1024 * 1024;
const OFFICE_ENTRY_LIMIT: u64 = 4 * 1024 * 1024;
const OFFICE_TOTAL_LIMIT: usize = 8 * 1024 * 1024;
const OFFICE_ARCHIVE_ENTRY_LIMIT: usize = 2048;
const EMAIL_HEADER_LIMIT: usize = 64 * 1024;
const EMAIL_PART_LIMIT: usize = 128;
const EMAIL_NESTING_LIMIT: usize = 4;

pub struct PreviewService {
    database: Arc<Database>,
    windows_host: Arc<WindowsPreviewHost>,
    active_session: Mutex<Option<ActivePreviewSession>>,
}

#[derive(Clone)]
struct ActivePreviewSession {
    id: String,
    native: bool,
}

impl PreviewService {
    pub fn new(database: Arc<Database>) -> Arc<Self> {
        Arc::new(Self {
            database,
            windows_host: WindowsPreviewHost::new(),
            active_session: Mutex::new(None),
        })
    }

    pub fn create_session(&self, document_id: &str) -> Result<PreviewSession, DomainError> {
        self.create_session_internal(document_id, None)
    }

    pub fn create_session_with_viewport(
        &self,
        document_id: &str,
        parent_window: isize,
        viewport: PreviewViewport,
    ) -> Result<PreviewSession, DomainError> {
        self.create_session_internal(document_id, Some((parent_window, viewport)))
    }

    fn create_session_internal(
        &self,
        document_id: &str,
        native_target: Option<(isize, PreviewViewport)>,
    ) -> Result<PreviewSession, DomainError> {
        let mut active = self.active_session.lock().map_err(|_| lock_error())?;
        let document = DocumentRepository::new(&self.database)
            .get(document_id)?
            .ok_or_else(|| document_not_found(document_id))?;
        let path = ShellService::new(&self.database).validated_document_path(document_id)?;
        let size_bytes = path
            .metadata()
            .map_err(|_| preview_file_error(document_id))?
            .len();
        let extension = document.extension.to_ascii_lowercase();
        if let Some(current) = active.as_ref() {
            if current.native {
                self.windows_host.unload(&current.id)?;
            }
        }
        *active = None;
        let (session_id, content, native) = if matches!(extension.as_str(), "doc" | "xls" | "ppt") {
            let (parent_window, viewport) = native_target.ok_or_else(native_target_required)?;
            (
                self.windows_host.start(path, parent_window, viewport)?,
                PreviewContent::Native,
                true,
            )
        } else {
            (
                Uuid::new_v4().to_string(),
                load_preview(&path, &extension, size_bytes, document_id)?,
                false,
            )
        };
        let session = PreviewSession {
            id: session_id,
            document_id: document_id.into(),
            file_name: document.file_name,
            extension,
            size_bytes,
            content,
        };
        *active = Some(ActivePreviewSession {
            id: session.id.clone(),
            native,
        });
        Ok(session)
    }

    pub fn resize_session(
        &self,
        session_id: &str,
        viewport: PreviewViewport,
    ) -> Result<(), DomainError> {
        let active = self
            .active_session
            .lock()
            .map_err(|_| lock_error())?
            .clone();
        let active = active
            .filter(|active| active.id == session_id)
            .ok_or_else(|| inactive_session(session_id))?;
        if active.native {
            self.windows_host.resize(session_id, viewport)?;
        }
        Ok(())
    }

    pub fn close_session(&self, session_id: &str) -> Result<(), DomainError> {
        let mut active = self.active_session.lock().map_err(|_| lock_error())?;
        let current = active
            .as_ref()
            .filter(|current| current.id == session_id)
            .cloned()
            .ok_or_else(|| inactive_session(session_id))?;
        if current.native {
            self.windows_host.unload(session_id)?;
        }
        *active = None;
        Ok(())
    }

    pub fn active_session_id(&self) -> Result<Option<String>, DomainError> {
        Ok(self
            .active_session
            .lock()
            .map_err(|_| lock_error())?
            .as_ref()
            .map(|active| active.id.clone()))
    }

    pub fn shutdown(&self) -> Result<(), DomainError> {
        let mut active = self.active_session.lock().map_err(|_| lock_error())?;
        if let Some(current) = active.as_ref() {
            if current.native {
                self.windows_host.unload(&current.id)?;
            }
        }
        *active = None;
        Ok(())
    }
}

fn inactive_session(session_id: &str) -> DomainError {
    DomainError {
        code: ErrorCode::InvalidInput,
        message: "预览会话已失效。".into(),
        field: Some(session_id.into()),
    }
}

fn native_target_required() -> DomainError {
    DomainError {
        code: ErrorCode::InvalidInput,
        message: "此文档格式需要指定 Windows 预览目标。".into(),
        field: Some("viewport".into()),
    }
}

fn load_preview(
    path: &std::path::Path,
    extension: &str,
    size: u64,
    document_id: &str,
) -> Result<PreviewContent, DomainError> {
    match extension {
        "txt" | "md" | "markdown" | "csv" | "json" | "yaml" | "yml" | "toml" => {
            text_preview(path, size, document_id, false)
        }
        "xml" => text_preview(path, size, document_id, true),
        "svg" => svg_preview(path, size, document_id),
        "eml" => email_preview(path, size, document_id),
        "pdf" => binary_preview(path, size, PDF_LIMIT, "application/pdf", document_id),
        "png" => binary_preview(path, size, IMAGE_LIMIT, "image/png", document_id),
        "jpg" | "jpeg" => binary_preview(path, size, IMAGE_LIMIT, "image/jpeg", document_id),
        "gif" => binary_preview(path, size, IMAGE_LIMIT, "image/gif", document_id),
        "webp" => binary_preview(path, size, IMAGE_LIMIT, "image/webp", document_id),
        "bmp" => binary_preview(path, size, IMAGE_LIMIT, "image/bmp", document_id),
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" => {
            if size > OFFICE_LIMIT {
                return Ok(limited(PreviewLimitReason::FileTooLarge));
            }
            Ok(office_preview(path, extension))
        }
        _ => Ok(limited(PreviewLimitReason::UnsupportedFormat)),
    }
}

pub(crate) enum ComparableTextResult {
    Text(String),
    Limited(PreviewLimitReason),
    NotText,
}

pub(crate) fn load_comparable_text(
    path: &Path,
    extension: &str,
    size: u64,
    document_id: &str,
) -> Result<ComparableTextResult, DomainError> {
    let content = match extension {
        "txt" | "md" | "markdown" | "csv" | "json" | "yaml" | "yml" | "toml" => {
            text_preview(path, size, document_id, false)?
        }
        "xml" => text_preview(path, size, document_id, true)?,
        "eml" => email_preview(path, size, document_id)?,
        _ => return Ok(ComparableTextResult::NotText),
    };
    Ok(match content {
        PreviewContent::Text { text } => ComparableTextResult::Text(text),
        PreviewContent::Office { sections } => ComparableTextResult::Text(
            sections
                .into_iter()
                .map(|section| format!("{}\n{}", section.label, section.text))
                .collect::<Vec<_>>()
                .join("\n\n"),
        ),
        PreviewContent::Limited { reason } => ComparableTextResult::Limited(reason),
        PreviewContent::Binary { .. } | PreviewContent::Native => ComparableTextResult::NotText,
    })
}

fn text_preview(
    path: &Path,
    size: u64,
    document_id: &str,
    validate: bool,
) -> Result<PreviewContent, DomainError> {
    if size > TEXT_LIMIT {
        return Ok(limited(PreviewLimitReason::FileTooLarge));
    }
    let bytes = read_file_limited(path, TEXT_LIMIT, document_id)?;
    let text = match String::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => return Ok(limited(PreviewLimitReason::InvalidContent)),
    };
    if validate && validate_xml(&text, false).is_err() {
        return Ok(limited(PreviewLimitReason::InvalidContent));
    }
    Ok(PreviewContent::Text { text })
}

fn svg_preview(path: &Path, size: u64, document_id: &str) -> Result<PreviewContent, DomainError> {
    let content = text_preview(path, size, document_id, false)?;
    match content {
        PreviewContent::Text { text } if validate_xml(&text, true).is_ok() => {
            Ok(PreviewContent::Text { text })
        }
        PreviewContent::Text { .. } => Ok(limited(PreviewLimitReason::InvalidContent)),
        limited => Ok(limited),
    }
}

fn binary_preview(
    path: &std::path::Path,
    size: u64,
    limit: u64,
    media_type: &str,
    document_id: &str,
) -> Result<PreviewContent, DomainError> {
    if size > limit {
        return Ok(limited(PreviewLimitReason::FileTooLarge));
    }
    let bytes = read_file_limited(path, limit, document_id)?;
    Ok(PreviewContent::Binary {
        media_type: media_type.into(),
        data_base64: STANDARD.encode(bytes),
    })
}

fn read_file_limited(
    path: &std::path::Path,
    limit: u64,
    document_id: &str,
) -> Result<Vec<u8>, DomainError> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| preview_file_error(document_id))?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| preview_file_error(document_id))?;
    if bytes.len() as u64 > limit {
        return Err(preview_file_error(document_id));
    }
    Ok(bytes)
}

fn office_preview(path: &std::path::Path, extension: &str) -> PreviewContent {
    let result = File::open(path)
        .map_err(|_| OfficeReadError::Invalid)
        .and_then(|file| ZipArchive::new(file).map_err(|_| OfficeReadError::Invalid))
        .and_then(|mut archive| {
            if archive.len() > OFFICE_ARCHIVE_ENTRY_LIMIT {
                return Err(OfficeReadError::TooLarge);
            }
            validate_archive_entries(&mut archive)?;
            match extension {
                "docx" => read_docx(&mut archive),
                "xlsx" => read_xlsx(&mut archive),
                "pptx" => read_pptx(&mut archive),
                "odt" | "ods" | "odp" => read_odf(&mut archive, extension),
                "epub" => read_epub(&mut archive),
                _ => Err(OfficeReadError::Invalid),
            }
        });
    match result {
        Ok(sections) if !sections.is_empty() => PreviewContent::Office { sections },
        Ok(_) | Err(OfficeReadError::Invalid) => limited(PreviewLimitReason::InvalidContent),
        Err(OfficeReadError::TooLarge) => limited(PreviewLimitReason::FileTooLarge),
    }
}

fn validate_archive_entries<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<(), OfficeReadError> {
    let mut names = BTreeSet::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| OfficeReadError::Invalid)?;
        let name = entry.name();
        if !safe_archive_path(name) || !names.insert(name.to_owned()) {
            return Err(OfficeReadError::Invalid);
        }
    }
    Ok(())
}

fn safe_archive_path(value: &str) -> bool {
    if value.is_empty() || value.starts_with('/') || value.contains(['\\', ':']) {
        return false;
    }
    Path::new(value)
        .components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn read_odf<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    extension: &str,
) -> Result<Vec<PreviewSection>, OfficeReadError> {
    let mut budget = OFFICE_TOTAL_LIMIT as u64;
    let xml =
        read_zip_text(archive, "content.xml", &mut budget)?.ok_or(OfficeReadError::Invalid)?;
    match extension {
        "odt" => {
            let text = extract_markup_text(&xml)?;
            ensure_office_total(text.len())?;
            Ok(vec![PreviewSection {
                label: "Document".into(),
                text,
            }])
        }
        "ods" => extract_container_sections(&xml, b"table", "Sheet"),
        "odp" => extract_container_sections(&xml, b"page", "Slide"),
        _ => Err(OfficeReadError::Invalid),
    }
}

fn read_epub<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<Vec<PreviewSection>, OfficeReadError> {
    let mut budget = OFFICE_TOTAL_LIMIT as u64;
    let container = read_zip_text(archive, "META-INF/container.xml", &mut budget)?
        .ok_or(OfficeReadError::Invalid)?;
    let package_path = xml_attribute(&container, b"rootfile", b"full-path")?
        .filter(|path| safe_archive_path(path))
        .ok_or(OfficeReadError::Invalid)?;
    let package =
        read_zip_text(archive, &package_path, &mut budget)?.ok_or(OfficeReadError::Invalid)?;
    let (manifest, spine) = epub_package(&package)?;
    let base = Path::new(&package_path)
        .parent()
        .unwrap_or_else(|| Path::new(""));
    let mut sections = Vec::new();
    let mut total = 0;
    for id in spine {
        let Some((href, media_type)) = manifest.get(&id) else {
            return Err(OfficeReadError::Invalid);
        };
        if media_type != "application/xhtml+xml" && media_type != "text/html" {
            continue;
        }
        let entry_path = resolve_archive_path(base, href).ok_or(OfficeReadError::Invalid)?;
        let markup =
            read_zip_text(archive, &entry_path, &mut budget)?.ok_or(OfficeReadError::Invalid)?;
        let text = extract_markup_text(&markup)?;
        total += text.len();
        ensure_office_total(total)?;
        sections.push(PreviewSection {
            label: format!("Chapter {}", sections.len() + 1),
            text,
        });
    }
    Ok(sections)
}

fn resolve_archive_path(base: &Path, href: &str) -> Option<String> {
    let href = href.split(['#', '?']).next().unwrap_or_default();
    if href.is_empty() || is_external_reference(href) {
        return None;
    }
    let path = base.join(href);
    let value = path.to_string_lossy().replace('\\', "/");
    safe_archive_path(&value).then_some(value)
}

type EpubManifest = BTreeMap<String, (String, String)>;

fn epub_package(xml: &str) -> Result<(EpubManifest, Vec<String>), OfficeReadError> {
    validate_xml(xml, false)?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut manifest = BTreeMap::new();
    let mut spine = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(event) | Event::Empty(event))
                if local_name(event.name().as_ref()) == b"item" =>
            {
                let attributes = xml_attributes(&event)?;
                let id = attributes
                    .get("id")
                    .cloned()
                    .ok_or(OfficeReadError::Invalid)?;
                let href = attributes
                    .get("href")
                    .cloned()
                    .ok_or(OfficeReadError::Invalid)?;
                let media_type = attributes.get("media-type").cloned().unwrap_or_default();
                if manifest.insert(id, (href, media_type)).is_some() {
                    return Err(OfficeReadError::Invalid);
                }
            }
            Ok(Event::Start(event) | Event::Empty(event))
                if local_name(event.name().as_ref()) == b"itemref" =>
            {
                let attributes = xml_attributes(&event)?;
                spine.push(
                    attributes
                        .get("idref")
                        .cloned()
                        .ok_or(OfficeReadError::Invalid)?,
                );
            }
            Ok(Event::DocType(_) | Event::PI(_)) => return Err(OfficeReadError::Invalid),
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
    if manifest.is_empty() || spine.is_empty() {
        return Err(OfficeReadError::Invalid);
    }
    Ok((manifest, spine))
}

fn read_docx<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<Vec<PreviewSection>, OfficeReadError> {
    let mut budget = OFFICE_TOTAL_LIMIT as u64;
    let xml = read_zip_text(archive, "word/document.xml", &mut budget)?
        .ok_or(OfficeReadError::Invalid)?;
    let text = extract_tagged_text(&xml, b"w:t", b"w:p")?;
    ensure_office_total(text.len())?;
    Ok(vec![PreviewSection {
        label: "Document".into(),
        text,
    }])
}

fn read_pptx<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<Vec<PreviewSection>, OfficeReadError> {
    let mut budget = OFFICE_TOTAL_LIMIT as u64;
    let mut names = archive_names(archive, "ppt/slides/slide", ".xml")?;
    names.sort_by_key(|name| numbered_entry(name, "ppt/slides/slide", ".xml"));
    let mut sections = Vec::new();
    let mut total = 0;
    for (index, name) in names.into_iter().enumerate() {
        let xml = read_zip_text(archive, &name, &mut budget)?.ok_or(OfficeReadError::Invalid)?;
        let text = extract_tagged_text(&xml, b"a:t", b"a:p")?;
        total += text.len();
        ensure_office_total(total)?;
        sections.push(PreviewSection {
            label: format!("Slide {}", index + 1),
            text,
        });
    }
    Ok(sections)
}

fn read_xlsx<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
) -> Result<Vec<PreviewSection>, OfficeReadError> {
    let mut budget = OFFICE_TOTAL_LIMIT as u64;
    let shared = read_zip_text(archive, "xl/sharedStrings.xml", &mut budget)?
        .map(|xml| extract_shared_strings(&xml))
        .transpose()?
        .unwrap_or_default();
    let mut names = archive_names(archive, "xl/worksheets/sheet", ".xml")?;
    names.sort_by_key(|name| numbered_entry(name, "xl/worksheets/sheet", ".xml"));
    let mut sections = Vec::new();
    let mut total = 0;
    for (index, name) in names.into_iter().enumerate() {
        let xml = read_zip_text(archive, &name, &mut budget)?.ok_or(OfficeReadError::Invalid)?;
        let text = extract_sheet_text(&xml, &shared)?;
        total += text.len();
        ensure_office_total(total)?;
        sections.push(PreviewSection {
            label: format!("Sheet {}", index + 1),
            text,
        });
    }
    Ok(sections)
}

fn archive_names<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    prefix: &str,
    suffix: &str,
) -> Result<Vec<String>, OfficeReadError> {
    let mut names = Vec::new();
    for index in 0..archive.len() {
        let name = archive
            .by_index(index)
            .map_err(|_| OfficeReadError::Invalid)?
            .name()
            .to_owned();
        if name.starts_with(prefix) && name.ends_with(suffix) {
            names.push(name);
        }
    }
    Ok(names)
}

fn numbered_entry(name: &str, prefix: &str, suffix: &str) -> u32 {
    name.strip_prefix(prefix)
        .and_then(|value| value.strip_suffix(suffix))
        .and_then(|value| value.parse().ok())
        .unwrap_or(u32::MAX)
}

fn read_zip_text<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    remaining_budget: &mut u64,
) -> Result<Option<String>, OfficeReadError> {
    let entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(_) => return Err(OfficeReadError::Invalid),
    };
    if entry.size() > OFFICE_ENTRY_LIMIT || entry.size() > *remaining_budget {
        return Err(OfficeReadError::TooLarge);
    }
    *remaining_budget -= entry.size();
    let mut bytes = Vec::new();
    entry
        .take(OFFICE_ENTRY_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| OfficeReadError::Invalid)?;
    if bytes.len() as u64 > OFFICE_ENTRY_LIMIT {
        return Err(OfficeReadError::TooLarge);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| OfficeReadError::Invalid)
}

fn local_name(name: &[u8]) -> &[u8] {
    name.rsplit(|byte| *byte == b':').next().unwrap_or(name)
}

fn xml_attributes(
    event: &quick_xml::events::BytesStart<'_>,
) -> Result<BTreeMap<String, String>, OfficeReadError> {
    let mut values = BTreeMap::new();
    for attribute in event.attributes() {
        let attribute = attribute.map_err(|_| OfficeReadError::Invalid)?;
        let key = std::str::from_utf8(local_name(attribute.key.as_ref()))
            .map_err(|_| OfficeReadError::Invalid)?
            .to_ascii_lowercase();
        let value = std::str::from_utf8(attribute.value.as_ref())
            .map_err(|_| OfficeReadError::Invalid)?
            .to_owned();
        values.insert(key, value);
    }
    Ok(values)
}

fn xml_attribute(
    xml: &str,
    element: &[u8],
    attribute: &[u8],
) -> Result<Option<String>, OfficeReadError> {
    validate_xml(xml, false)?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event() {
            Ok(Event::Start(event) | Event::Empty(event))
                if local_name(event.name().as_ref()) == element =>
            {
                return Ok(xml_attributes(&event)?.remove(
                    std::str::from_utf8(attribute).map_err(|_| OfficeReadError::Invalid)?,
                ));
            }
            Ok(Event::Eof) => return Ok(None),
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
}

fn validate_xml(xml: &str, svg: bool) -> Result<(), OfficeReadError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut depth = 0usize;
    let mut roots = 0usize;
    let mut style_depth = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                if depth == 0 {
                    roots += 1;
                    if svg && !local_name(event.name().as_ref()).eq_ignore_ascii_case(b"svg") {
                        return Err(OfficeReadError::Invalid);
                    }
                }
                validate_xml_element(&event, svg)?;
                if svg && local_name(event.name().as_ref()).eq_ignore_ascii_case(b"style") {
                    style_depth = Some(depth);
                }
                depth += 1;
            }
            Ok(Event::Empty(event)) => {
                if depth == 0 {
                    roots += 1;
                    if svg && !local_name(event.name().as_ref()).eq_ignore_ascii_case(b"svg") {
                        return Err(OfficeReadError::Invalid);
                    }
                }
                validate_xml_element(&event, svg)?;
            }
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return Err(OfficeReadError::Invalid);
                }
                depth -= 1;
                if style_depth == Some(depth) {
                    style_depth = None;
                }
            }
            Ok(Event::Text(event)) => {
                let text = event.decode().map_err(|_| OfficeReadError::Invalid)?;
                if depth == 0 && !text.trim().is_empty() {
                    return Err(OfficeReadError::Invalid);
                }
                if svg && style_depth.is_some() {
                    let text = text.to_ascii_lowercase();
                    if text.contains("url(") || text.contains("@import") {
                        return Err(OfficeReadError::Invalid);
                    }
                }
            }
            Ok(Event::DocType(_) | Event::PI(_)) => return Err(OfficeReadError::Invalid),
            Ok(Event::Eof) if depth == 0 && roots == 1 => return Ok(()),
            Ok(Event::Eof) => return Err(OfficeReadError::Invalid),
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
}

fn validate_xml_element(
    event: &quick_xml::events::BytesStart<'_>,
    svg: bool,
) -> Result<(), OfficeReadError> {
    let element = local_name(event.name().as_ref()).to_ascii_lowercase();
    if svg && (element == b"script" || element == b"foreignobject") {
        return Err(OfficeReadError::Invalid);
    }
    for (key, value) in xml_attributes(event)? {
        let value = value.trim().to_ascii_lowercase();
        if svg && key.starts_with("on") {
            return Err(OfficeReadError::Invalid);
        }
        if key == "style" && (value.contains("url(") || value.contains("@import")) {
            return Err(OfficeReadError::Invalid);
        }
        if key == "href" || key == "src" {
            let unsafe_reference = if svg {
                !value.is_empty() && !value.starts_with('#')
            } else {
                is_external_reference(&value)
            };
            if unsafe_reference {
                return Err(OfficeReadError::Invalid);
            }
        }
    }
    Ok(())
}

fn is_external_reference(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if value.starts_with("//") {
        return true;
    }
    value
        .split_once(':')
        .map(|(scheme, _)| {
            !scheme.is_empty()
                && scheme
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        })
        .unwrap_or(false)
}

fn extract_markup_text(xml: &str) -> Result<String, OfficeReadError> {
    validate_xml(xml, false)?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut output = String::new();
    let mut ignored_styles = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = local_name(event.name().as_ref()).to_ascii_lowercase();
                if name == b"style" {
                    ignored_styles += 1;
                }
            }
            Ok(Event::End(event)) => {
                let name = local_name(event.name().as_ref()).to_ascii_lowercase();
                if name == b"style" {
                    ignored_styles = ignored_styles.saturating_sub(1);
                } else if ignored_styles == 0
                    && name_is(
                        name.as_slice(),
                        &[
                            b"p", b"div", b"li", b"h1", b"h2", b"h3", b"h4", b"h5", b"h6", b"tr",
                        ],
                    )
                {
                    push_separator(&mut output, '\n');
                } else if ignored_styles == 0 && name_is(name.as_slice(), &[b"td", b"th"]) {
                    push_separator(&mut output, '\t');
                }
            }
            Ok(Event::Empty(event))
                if ignored_styles == 0
                    && local_name(event.name().as_ref()).eq_ignore_ascii_case(b"br") =>
            {
                push_separator(&mut output, '\n');
            }
            Ok(Event::Text(event)) if ignored_styles == 0 => {
                output.push_str(
                    event
                        .decode()
                        .map_err(|_| OfficeReadError::Invalid)?
                        .as_ref(),
                );
            }
            Ok(Event::CData(event)) if ignored_styles == 0 => {
                output.push_str(
                    event
                        .decode()
                        .map_err(|_| OfficeReadError::Invalid)?
                        .as_ref(),
                );
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
    Ok(output.trim().to_owned())
}

fn extract_container_sections(
    xml: &str,
    container: &[u8],
    label: &str,
) -> Result<Vec<PreviewSection>, OfficeReadError> {
    validate_xml(xml, false)?;
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut sections = Vec::new();
    let mut current = None::<String>;
    let mut total = 0;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if local_name(event.name().as_ref()) == container => {
                if current.is_some() {
                    return Err(OfficeReadError::Invalid);
                }
                current = Some(String::new());
            }
            Ok(Event::End(event)) if local_name(event.name().as_ref()) == container => {
                let text = current.take().ok_or(OfficeReadError::Invalid)?;
                let text = text.trim().to_owned();
                total += text.len();
                ensure_office_total(total)?;
                sections.push(PreviewSection {
                    label: format!("{label} {}", sections.len() + 1),
                    text,
                });
            }
            Ok(Event::End(event)) if current.is_some() => {
                let event_name = event.name();
                let name = local_name(event_name.as_ref());
                if name_is(name, &[b"p", b"h", b"table-row"]) {
                    push_separator(current.as_mut().unwrap(), '\n');
                } else if name == b"table-cell" {
                    push_separator(current.as_mut().unwrap(), '\t');
                }
            }
            Ok(Event::Text(event)) if current.is_some() => {
                current.as_mut().unwrap().push_str(
                    event
                        .decode()
                        .map_err(|_| OfficeReadError::Invalid)?
                        .as_ref(),
                );
            }
            Ok(Event::CData(event)) if current.is_some() => {
                current.as_mut().unwrap().push_str(
                    event
                        .decode()
                        .map_err(|_| OfficeReadError::Invalid)?
                        .as_ref(),
                );
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
    if current.is_some() {
        return Err(OfficeReadError::Invalid);
    }
    Ok(sections)
}

fn extract_tagged_text(
    xml: &str,
    text_tag: &[u8],
    paragraph_tag: &[u8],
) -> Result<String, OfficeReadError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut output = String::new();
    let mut capture = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.name().as_ref() == text_tag => capture = true,
            Ok(Event::End(event)) if event.name().as_ref() == text_tag => capture = false,
            Ok(Event::End(event)) if event.name().as_ref() == paragraph_tag => {
                push_separator(&mut output, '\n')
            }
            Ok(Event::Text(event)) if capture => output.push_str(
                event
                    .decode()
                    .map_err(|_| OfficeReadError::Invalid)?
                    .as_ref(),
            ),
            Ok(Event::CData(event)) if capture => output.push_str(
                event
                    .decode()
                    .map_err(|_| OfficeReadError::Invalid)?
                    .as_ref(),
            ),
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
    Ok(output.trim().to_owned())
}

fn extract_shared_strings(xml: &str) -> Result<Vec<String>, OfficeReadError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut values = Vec::new();
    let mut value = String::new();
    let mut capture = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.name().as_ref() == b"t" => capture = true,
            Ok(Event::End(event)) if event.name().as_ref() == b"t" => capture = false,
            Ok(Event::End(event)) if event.name().as_ref() == b"si" => {
                values.push(std::mem::take(&mut value));
            }
            Ok(Event::Text(event)) if capture => value.push_str(
                event
                    .decode()
                    .map_err(|_| OfficeReadError::Invalid)?
                    .as_ref(),
            ),
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
    Ok(values)
}

fn extract_sheet_text(xml: &str, shared: &[String]) -> Result<String, OfficeReadError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut output = String::new();
    let mut value = String::new();
    let mut capture = false;
    let mut shared_cell = false;
    let mut first_cell = true;
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) if event.name().as_ref() == b"c" => {
                shared_cell = event.attributes().flatten().any(|attribute| {
                    attribute.key.as_ref() == b"t" && attribute.value.as_ref() == b"s"
                });
                value.clear();
            }
            Ok(Event::Start(event))
                if event.name().as_ref() == b"v" || event.name().as_ref() == b"t" =>
            {
                capture = true;
            }
            Ok(Event::End(event))
                if event.name().as_ref() == b"v" || event.name().as_ref() == b"t" =>
            {
                capture = false;
            }
            Ok(Event::End(event)) if event.name().as_ref() == b"c" => {
                if !first_cell {
                    output.push('\t');
                }
                let rendered = if shared_cell {
                    value
                        .parse::<usize>()
                        .ok()
                        .and_then(|index| shared.get(index))
                        .map(String::as_str)
                        .unwrap_or_default()
                } else {
                    value.as_str()
                };
                output.push_str(rendered);
                first_cell = false;
            }
            Ok(Event::End(event)) if event.name().as_ref() == b"row" => {
                push_separator(&mut output, '\n');
                first_cell = true;
            }
            Ok(Event::Text(event)) if capture => value.push_str(
                event
                    .decode()
                    .map_err(|_| OfficeReadError::Invalid)?
                    .as_ref(),
            ),
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(OfficeReadError::Invalid),
        }
    }
    Ok(output.trim().to_owned())
}

fn push_separator(output: &mut String, separator: char) {
    if !output.is_empty() && !output.ends_with(separator) {
        output.push(separator);
    }
}

fn name_is(name: &[u8], candidates: &[&[u8]]) -> bool {
    candidates.contains(&name)
}

fn ensure_office_total(size: usize) -> Result<(), OfficeReadError> {
    if size > OFFICE_TOTAL_LIMIT {
        Err(OfficeReadError::TooLarge)
    } else {
        Ok(())
    }
}

fn email_preview(path: &Path, size: u64, document_id: &str) -> Result<PreviewContent, DomainError> {
    if size > TEXT_LIMIT {
        return Ok(limited(PreviewLimitReason::FileTooLarge));
    }
    let bytes = read_file_limited(path, TEXT_LIMIT, document_id)?;
    let message = match String::from_utf8(bytes) {
        Ok(message) => message,
        Err(_) => return Ok(limited(PreviewLimitReason::InvalidContent)),
    };
    match parse_email(&message) {
        Ok(sections) if !sections.is_empty() => Ok(PreviewContent::Office { sections }),
        Ok(_) | Err(OfficeReadError::Invalid) => Ok(limited(PreviewLimitReason::InvalidContent)),
        Err(OfficeReadError::TooLarge) => Ok(limited(PreviewLimitReason::FileTooLarge)),
    }
}

struct EmailBudget {
    remaining: usize,
    part_count: usize,
}

fn parse_email(message: &str) -> Result<Vec<PreviewSection>, OfficeReadError> {
    let (headers, body) = split_email_headers(message)?;
    let headers = parse_email_headers(headers)?;
    let mut sections = Vec::new();
    let mut summary = String::new();
    for (label, name) in [
        ("From", "from"),
        ("To", "to"),
        ("Subject", "subject"),
        ("Date", "date"),
    ] {
        if let Some(value) = headers.get(name) {
            if !summary.is_empty() {
                summary.push('\n');
            }
            summary.push_str(label);
            summary.push_str(": ");
            summary.push_str(value);
        }
    }
    if !summary.is_empty() {
        sections.push(PreviewSection {
            label: "Headers".into(),
            text: summary,
        });
    }

    let mut bodies = Vec::new();
    let mut budget = EmailBudget {
        remaining: TEXT_LIMIT as usize,
        part_count: 0,
    };
    collect_email_bodies(&headers, body, 0, &mut budget, &mut bodies)?;
    for (index, body) in bodies.into_iter().enumerate() {
        sections.push(PreviewSection {
            label: format!("Body {}", index + 1),
            text: body,
        });
    }
    Ok(sections)
}

fn split_email_headers(message: &str) -> Result<(&str, &str), OfficeReadError> {
    let split = message
        .find("\r\n\r\n")
        .map(|index| (index, 4))
        .or_else(|| message.find("\n\n").map(|index| (index, 2)))
        .ok_or(OfficeReadError::Invalid)?;
    if split.0 > EMAIL_HEADER_LIMIT {
        return Err(OfficeReadError::TooLarge);
    }
    Ok((&message[..split.0], &message[split.0 + split.1..]))
}

fn parse_email_headers(headers: &str) -> Result<BTreeMap<String, String>, OfficeReadError> {
    let normalized = headers.replace("\r\n", "\n");
    if normalized.contains('\r') {
        return Err(OfficeReadError::Invalid);
    }
    let mut unfolded = Vec::<String>::new();
    for line in normalized.lines() {
        if line.starts_with([' ', '\t']) {
            let previous = unfolded.last_mut().ok_or(OfficeReadError::Invalid)?;
            previous.push(' ');
            previous.push_str(line.trim());
        } else {
            unfolded.push(line.to_owned());
        }
    }
    let mut values = BTreeMap::new();
    for line in unfolded {
        let (name, value) = line.split_once(':').ok_or(OfficeReadError::Invalid)?;
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || value.chars().any(char::is_control)
        {
            return Err(OfficeReadError::Invalid);
        }
        values
            .entry(name)
            .and_modify(|current: &mut String| {
                current.push_str(", ");
                current.push_str(value.trim());
            })
            .or_insert_with(|| value.trim().to_owned());
    }
    Ok(values)
}

fn collect_email_bodies(
    headers: &BTreeMap<String, String>,
    body: &str,
    depth: usize,
    budget: &mut EmailBudget,
    output: &mut Vec<String>,
) -> Result<(), OfficeReadError> {
    if depth > EMAIL_NESTING_LIMIT {
        return Err(OfficeReadError::TooLarge);
    }
    if is_email_attachment(headers) {
        return Ok(());
    }
    let content_type = headers
        .get("content-type")
        .map(String::as_str)
        .unwrap_or("text/plain");
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if media_type.starts_with("multipart/") {
        let boundary = email_parameter(content_type, "boundary")
            .filter(|value| !value.is_empty() && value.len() <= 70 && !value.contains(['\r', '\n']))
            .ok_or(OfficeReadError::Invalid)?;
        for part in split_email_multipart(body, &boundary)? {
            budget.part_count += 1;
            if budget.part_count > EMAIL_PART_LIMIT {
                return Err(OfficeReadError::TooLarge);
            }
            let part = part.trim_matches(['\r', '\n']);
            if part.is_empty() {
                continue;
            }
            let (part_headers, part_body) = split_email_headers(part)?;
            let part_headers = parse_email_headers(part_headers)?;
            collect_email_bodies(&part_headers, part_body, depth + 1, budget, output)?;
        }
        return Ok(());
    }
    if media_type != "text/plain" && media_type != "text/html" {
        return Ok(());
    }
    let decoded = decode_email_body(headers, body)?;
    if decoded.len() > budget.remaining {
        return Err(OfficeReadError::TooLarge);
    }
    budget.remaining -= decoded.len();
    let text = String::from_utf8(decoded).map_err(|_| OfficeReadError::Invalid)?;
    let text = if media_type == "text/html" {
        email_html_text(&text)?
    } else {
        text.trim().to_owned()
    };
    if !text.is_empty() {
        output.push(text);
    }
    Ok(())
}

fn split_email_multipart(body: &str, boundary: &str) -> Result<Vec<String>, OfficeReadError> {
    let marker = format!("--{boundary}");
    let closing_marker = format!("{marker}--");
    let mut parts = Vec::new();
    let mut current = None::<String>;
    let mut closed = false;
    for line in body.split_inclusive('\n') {
        let delimiter = line.trim_end_matches(['\r', '\n']);
        if delimiter == marker || delimiter == closing_marker {
            if let Some(part) = current.take() {
                parts.push(part);
            }
            if delimiter == closing_marker {
                closed = true;
                break;
            }
            current = Some(String::new());
        } else if let Some(part) = current.as_mut() {
            part.push_str(line);
        }
    }
    if !closed {
        return Err(OfficeReadError::Invalid);
    }
    Ok(parts)
}

fn email_parameter(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|parameter| {
        let (key, value) = parameter.trim().split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().trim_matches(['"', '\'']).to_owned())
    })
}

fn is_email_attachment(headers: &BTreeMap<String, String>) -> bool {
    headers.get("content-disposition").is_some_and(|value| {
        value.to_ascii_lowercase().contains("attachment")
            || email_parameter(value, "filename").is_some()
    }) || headers
        .get("content-type")
        .is_some_and(|value| email_parameter(value, "name").is_some())
}

fn decode_email_body(
    headers: &BTreeMap<String, String>,
    body: &str,
) -> Result<Vec<u8>, OfficeReadError> {
    match headers
        .get("content-transfer-encoding")
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("base64") => {
            let encoded = body
                .bytes()
                .filter(|byte| !byte.is_ascii_whitespace())
                .collect::<Vec<_>>();
            STANDARD
                .decode(encoded)
                .map_err(|_| OfficeReadError::Invalid)
        }
        Some("quoted-printable") => decode_quoted_printable(body.as_bytes()),
        Some("7bit" | "8bit" | "binary") | None => Ok(body.as_bytes().to_vec()),
        Some(_) => Err(OfficeReadError::Invalid),
    }
}

fn decode_quoted_printable(bytes: &[u8]) -> Result<Vec<u8>, OfficeReadError> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'=' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        if bytes.get(index + 1..index + 3) == Some(b"\r\n") {
            index += 3;
            continue;
        }
        if bytes.get(index + 1) == Some(&b'\n') {
            index += 2;
            continue;
        }
        let high = bytes
            .get(index + 1)
            .and_then(|value| hex_value(*value))
            .ok_or(OfficeReadError::Invalid)?;
        let low = bytes
            .get(index + 2)
            .and_then(|value| hex_value(*value))
            .ok_or(OfficeReadError::Invalid)?;
        decoded.push(high * 16 + low);
        index += 3;
    }
    Ok(decoded)
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn email_html_text(html: &str) -> Result<String, OfficeReadError> {
    let lower = html.to_ascii_lowercase();
    if lower.contains("<script")
        || lower.contains("<style")
        || lower.contains("url(")
        || html_has_external_reference(&lower)
    {
        return Err(OfficeReadError::Invalid);
    }
    let mut output = String::new();
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' if !in_tag => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                push_separator(&mut output, ' ');
            }
            _ if !in_tag => output.push(character),
            _ => {}
        }
    }
    if in_tag {
        return Err(OfficeReadError::Invalid);
    }
    Ok(output.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn html_has_external_reference(html: &str) -> bool {
    ["src", "href"].into_iter().any(|attribute| {
        let mut remaining = html;
        while let Some(index) = remaining.find(attribute) {
            remaining = &remaining[index + attribute.len()..];
            let previous = html[..html.len() - remaining.len() - attribute.len()]
                .chars()
                .next_back();
            if previous.is_some_and(|character| character.is_ascii_alphanumeric()) {
                continue;
            }
            let candidate = remaining.trim_start();
            let Some(candidate) = candidate.strip_prefix('=') else {
                continue;
            };
            let candidate = candidate.trim_start();
            let quote = candidate.starts_with(['"', '\'']).then(|| &candidate[..1]);
            let value = quote.map_or(candidate, |quote| &candidate[quote.len()..]);
            let end = quote
                .and_then(|quote| value.find(quote))
                .unwrap_or_else(|| {
                    value
                        .find(|character: char| character.is_ascii_whitespace() || character == '>')
                        .unwrap_or(value.len())
                });
            if is_external_reference(&value[..end]) {
                return true;
            }
        }
        false
    })
}

fn limited(reason: PreviewLimitReason) -> PreviewContent {
    PreviewContent::Limited { reason }
}

fn document_not_found(document_id: &str) -> DomainError {
    DomainError {
        code: ErrorCode::DocumentNotFound,
        message: "选中的文档在本地索引中不存在。".into(),
        field: Some(document_id.into()),
    }
}

fn preview_file_error(document_id: &str) -> DomainError {
    DomainError {
        code: ErrorCode::FileSystemError,
        message: "无法加载选中的文档以进行预览。".into(),
        field: Some(document_id.into()),
    }
}

fn lock_error() -> DomainError {
    DomainError {
        code: ErrorCode::InternalError,
        message: "预览会话状态不可用。".into(),
        field: None,
    }
}

#[derive(Debug)]
enum OfficeReadError {
    Invalid,
    TooLarge,
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use tempfile::TempDir;
    use zip::{write::SimpleFileOptions, ZipWriter};

    use super::*;
    use crate::{
        domain::models::{SearchQuery, SortDirection, SortField},
        repositories::{
            DocumentRecord, IndexSourceRecord, IndexSourceRepository, TopicRecord, TopicRepository,
        },
        services::SearchService,
    };

    fn fixture(extension: &str, bytes: &[u8]) -> (TempDir, Arc<Database>, Arc<PreviewService>) {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("source");
        std::fs::create_dir(&source_path).unwrap();
        let file_path = source_path.join(format!("Preview.{extension}"));
        std::fs::write(&file_path, bytes).unwrap();
        let database = Arc::new(Database::open_in_memory().unwrap());
        IndexSourceRepository::new(&database)
            .upsert(&IndexSourceRecord {
                id: "source-a".into(),
                path: source_path.to_string_lossy().into_owned(),
                display_name: "Source".into(),
                enabled: true,
                status: "ready".into(),
                added_at: "2026-07-24T08:00:00Z".into(),
                last_scan_at: None,
                last_success_at: None,
            })
            .unwrap();
        TopicRepository::new(&database)
            .upsert(&TopicRecord {
                id: "topic-a".into(),
                canonical_name: "preview".into(),
                display_name: "Preview".into(),
                display_name_manual: false,
                grouping_confidence: "high".into(),
                newest_created_document_id: None,
                recently_modified_document_id: None,
                created_at: "2026-07-24T08:00:00Z".into(),
                updated_at: "2026-07-24T08:00:00Z".into(),
            })
            .unwrap();
        DocumentRepository::new(&database)
            .upsert_batch(&[DocumentRecord {
                id: "document-a".into(),
                source_id: "source-a".into(),
                topic_id: "topic-a".into(),
                absolute_path: file_path.to_string_lossy().into_owned(),
                file_identity: None,
                file_name: format!("Preview.{extension}"),
                normalized_name: "Preview".into(),
                extension: extension.into(),
                version_label: None,
                version_sort_key: None,
                size_bytes: bytes.len() as i64,
                created_at: None,
                modified_at: None,
                availability: "available".into(),
                manual_topic: false,
                indexed_at: "scan-a".into(),
            }])
            .unwrap();
        let service = PreviewService::new(database.clone());
        (directory, database, service)
    }

    fn docx(body: &str) -> Vec<u8> {
        zip_fixture(&[(
            "word/document.xml",
            &format!(
                "<w:document><w:body><w:p><w:r><w:t>{body}</w:t></w:r></w:p></w:body></w:document>"
            ),
        )])
    }

    fn zip_fixture(entries: &[(&str, &str)]) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut archive = ZipWriter::new(cursor);
        for (name, body) in entries {
            archive
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(body.as_bytes()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    #[test]
    fn text_preview_replaces_and_releases_the_active_session() {
        let (_directory, _database, service) = fixture("txt", b"hello preview");
        let first = service.create_session("document-a").unwrap();
        assert_eq!(
            first.content,
            PreviewContent::Text {
                text: "hello preview".into()
            }
        );

        let second = service.create_session("document-a").unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(
            service.active_session_id().unwrap(),
            Some(second.id.clone())
        );
        assert_eq!(
            service.close_session(&first.id).unwrap_err().code,
            ErrorCode::InvalidInput
        );
        service.close_session(&second.id).unwrap();
        assert_eq!(service.active_session_id().unwrap(), None);
    }

    #[test]
    fn built_in_preview_resize_requires_the_active_session() {
        let (_directory, _database, service) = fixture("txt", b"hello preview");
        let session = service.create_session("document-a").unwrap();
        let viewport = PreviewViewport {
            x: 0,
            y: 0,
            width: 800,
            height: 600,
        };

        service.resize_session(&session.id, viewport).unwrap();
        service.close_session(&session.id).unwrap();
        assert_eq!(
            service
                .resize_session(&session.id, viewport)
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn shutdown_releases_the_active_preview_session() {
        let (_directory, _database, service) = fixture("txt", b"hello preview");
        service.create_session("document-a").unwrap();

        service.shutdown().unwrap();

        assert_eq!(service.active_session_id().unwrap(), None);
        service.shutdown().unwrap();
    }

    #[test]
    fn oversized_text_returns_a_safe_limited_session() {
        let bytes = vec![b'a'; TEXT_LIMIT as usize + 1];
        let (_directory, _database, service) = fixture("txt", &bytes);
        let session = service.create_session("document-a").unwrap();
        assert_eq!(session.content, limited(PreviewLimitReason::FileTooLarge));
    }

    #[test]
    fn structured_text_and_xml_use_bounded_text_preview() {
        for extension in ["yaml", "yml", "toml"] {
            let (_directory, _database, service) = fixture(extension, b"key = value");
            let session = service.create_session("document-a").unwrap();
            assert_eq!(
                session.content,
                PreviewContent::Text {
                    text: "key = value".into()
                }
            );
        }

        let (_directory, _database, service) = fixture("xml", b"<root><item>value</item></root>");
        assert!(matches!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Text { .. }
        ));
        let (_directory, _database, service) = fixture("xml", b"<!DOCTYPE root><root />");
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            limited(PreviewLimitReason::InvalidContent)
        );
    }

    #[test]
    fn svg_rejects_scripts_and_external_resources() {
        let safe =
            br#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10" /></svg>"#;
        let (_directory, _database, service) = fixture("svg", safe);
        assert!(matches!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Text { .. }
        ));

        for unsafe_svg in [
            br#"<svg><script>alert(1)</script></svg>"#.as_slice(),
            br#"<svg><image href="https://example.com/image.png" /></svg>"#.as_slice(),
            br#"<svg><style>@import "https://example.com/theme.css";</style></svg>"#.as_slice(),
            br#"<html><p>not svg</p></html>"#.as_slice(),
        ] {
            let (_directory, _database, service) = fixture("svg", unsafe_svg);
            assert_eq!(
                service.create_session("document-a").unwrap().content,
                limited(PreviewLimitReason::InvalidContent)
            );
        }
    }

    #[test]
    fn odf_and_epub_extract_segmented_text() {
        let odt = zip_fixture(&[(
            "content.xml",
            "<office:document><office:body><text:p>First</text:p><text:p>Second</text:p></office:body></office:document>",
        )]);
        let (_directory, _database, service) = fixture("odt", &odt);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Office {
                sections: vec![PreviewSection {
                    label: "Document".into(),
                    text: "First\nSecond".into(),
                }]
            }
        );

        let ods = zip_fixture(&[(
            "content.xml",
            "<office:document><table:table><table:table-row><table:table-cell><text:p>Cell A</text:p></table:table-cell><table:table-cell><text:p>Cell B</text:p></table:table-cell></table:table-row></table:table></office:document>",
        )]);
        let (_directory, _database, service) = fixture("ods", &ods);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Office {
                sections: vec![PreviewSection {
                    label: "Sheet 1".into(),
                    text: "Cell A\n\tCell B".into(),
                }]
            }
        );

        let odp = zip_fixture(&[(
            "content.xml",
            "<office:document><draw:page><text:p>Slide text</text:p></draw:page></office:document>",
        )]);
        let (_directory, _database, service) = fixture("odp", &odp);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Office {
                sections: vec![PreviewSection {
                    label: "Slide 1".into(),
                    text: "Slide text".into(),
                }]
            }
        );

        let epub = zip_fixture(&[
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OPS/package.opf" /></rootfiles></container>"#,
            ),
            (
                "OPS/package.opf",
                r#"<package><manifest><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml" /></manifest><spine><itemref idref="chapter" /></spine></package>"#,
            ),
            (
                "OPS/chapter.xhtml",
                "<html><body><h1>Chapter title</h1><p>Chapter body</p></body></html>",
            ),
        ]);
        let (_directory, _database, service) = fixture("epub", &epub);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Office {
                sections: vec![PreviewSection {
                    label: "Chapter 1".into(),
                    text: "Chapter title\nChapter body".into(),
                }]
            }
        );
    }

    #[test]
    fn eml_decodes_text_and_skips_attachment_bodies() {
        let message = b"From: sender@example.com\r\nSubject: Preview\r\nContent-Type: multipart/mixed; boundary=sample\r\n\r\n--sample\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nVisible=20body\r\n--sample\r\nContent-Type: text/plain; name=secret.txt\r\nContent-Disposition: attachment; filename=secret.txt\r\n\r\nattachment-secret\r\n--sample--\r\n";
        let (_directory, _database, service) = fixture("eml", message);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            PreviewContent::Office {
                sections: vec![
                    PreviewSection {
                        label: "Headers".into(),
                        text: "From: sender@example.com\nSubject: Preview".into(),
                    },
                    PreviewSection {
                        label: "Body 1".into(),
                        text: "Visible body".into(),
                    },
                ]
            }
        );

        let external =
            b"Content-Type: text/html\r\n\r\n<img src=\"https://example.com/pixel.png\">";
        let (_directory, _database, service) = fixture("eml", external);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            limited(PreviewLimitReason::InvalidContent)
        );
    }

    #[test]
    fn archive_paths_reject_traversal_and_windows_drives() {
        assert!(safe_archive_path("OPS/chapter.xhtml"));
        assert!(!safe_archive_path("../chapter.xhtml"));
        assert!(!safe_archive_path("C:/chapter.xhtml"));
        assert!(!safe_archive_path("OPS\\chapter.xhtml"));

        let archive = zip_fixture(&[("../content.xml", "<document />")]);
        let (_directory, _database, service) = fixture("odt", &archive);
        assert_eq!(
            service.create_session("document-a").unwrap().content,
            limited(PreviewLimitReason::InvalidContent)
        );
    }

    #[test]
    fn office_preview_is_ephemeral_and_never_enters_search() {
        let secret_body = "body-token-never-indexed";
        let bytes = docx(secret_body);
        let (_directory, database, service) = fixture("docx", &bytes);
        let session = service.create_session("document-a").unwrap();
        assert_eq!(
            session.content,
            PreviewContent::Office {
                sections: vec![PreviewSection {
                    label: "Document".into(),
                    text: secret_body.into(),
                }],
            }
        );

        let results = SearchService::new(&database)
            .search_topics(SearchQuery {
                text: secret_body.into(),
                source_ids: vec![],
                extensions: vec![],
                availabilities: vec![],
                directory: None,
                created_from: None,
                created_to: None,
                modified_from: None,
                modified_to: None,
                sort_by: SortField::ModifiedAt,
                sort_direction: SortDirection::Desc,
                page: 1,
                page_size: 20,
            })
            .unwrap();
        assert_eq!(results.total, 0);
    }
}
