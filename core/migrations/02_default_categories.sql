INSERT INTO categories (
    id,
    name,
    color_hex,
    position,
    created_at,
    updated_at
)
SELECT
    column1,
    CASE WHEN :language LIKE 'pt%' THEN column3 ELSE column2 END,
    column4,
    column5,
    :now,
    :now
FROM (
    VALUES
    ('00000000-0000-4000-8000-000000000001', 'Fruit & veg', 'Frutas e legumes', '#4E9A4A', 1),
    ('00000000-0000-4000-8000-000000000002', 'Bakery', 'Padaria', '#B07A45', 2),
    ('00000000-0000-4000-8000-000000000003', 'Meat & fish', 'Talho e peixaria', '#D0605E', 3),
    ('00000000-0000-4000-8000-000000000004', 'Dairy & eggs', 'Laticínios e ovos', '#AD8726', 4),
    ('00000000-0000-4000-8000-000000000005', 'Frozen', 'Congelados', '#4A7CCB', 5),
    ('00000000-0000-4000-8000-000000000006', 'Pantry', 'Mercearia', '#C9773A', 6),
    ('00000000-0000-4000-8000-000000000007', 'Drinks', 'Bebidas', '#2F9A95', 7),
    ('00000000-0000-4000-8000-000000000008', 'Household', 'Casa e limpeza', '#8C7BD0', 8),
    ('00000000-0000-4000-8000-000000000009', 'Personal care', 'Higiene pessoal', '#C95F9A', 9)
)