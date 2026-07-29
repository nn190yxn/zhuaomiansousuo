INSERT INTO extension_rules(id, extension, built_in, enabled) VALUES
    ('builtin-odt', 'odt', 1, 1),
    ('builtin-ods', 'ods', 1, 1),
    ('builtin-odp', 'odp', 1, 1),
    ('builtin-epub', 'epub', 1, 1),
    ('builtin-eml', 'eml', 1, 1),
    ('builtin-svg', 'svg', 1, 1),
    ('builtin-xml', 'xml', 1, 1),
    ('builtin-yaml', 'yaml', 1, 1),
    ('builtin-yml', 'yml', 1, 1),
    ('builtin-toml', 'toml', 1, 1)
ON CONFLICT DO NOTHING;
