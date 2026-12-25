INSERT INTO categories (
    id,
    name,
    normalized_name,
    color_hex,
    position,
    created_at,
    updated_at
)
SELECT
    column1,
    CASE WHEN :language LIKE 'pt%' THEN column4 ELSE column2 END,
    CASE WHEN :language LIKE 'pt%' THEN column5 ELSE column3 END,
    column6,
    column7,
    :now,
    :now
FROM (
    VALUES
    ('00000000-0000-4000-8000-000000000001', 'Fruit & veg', 'fruit & veg', 'Frutas e legumes', 'frutas e legumes', '#4E9A4A', 1),
    ('00000000-0000-4000-8000-000000000002', 'Bakery', 'bakery', 'Padaria', 'padaria', '#B07A45', 2),
    ('00000000-0000-4000-8000-000000000003', 'Meat & fish', 'meat & fish', 'Talho e peixaria', 'talho e peixaria', '#D0605E', 3),
    ('00000000-0000-4000-8000-000000000004', 'Dairy & eggs', 'dairy & eggs', 'Laticínios e ovos', 'laticinios e ovos', '#AD8726', 4),
    ('00000000-0000-4000-8000-000000000005', 'Frozen', 'frozen', 'Congelados', 'congelados', '#4A7CCB', 5),
    ('00000000-0000-4000-8000-000000000006', 'Pantry', 'pantry', 'Mercearia', 'mercearia', '#C9773A', 6),
    ('00000000-0000-4000-8000-000000000007', 'Drinks', 'drinks', 'Bebidas', 'bebidas', '#2F9A95', 7),
    ('00000000-0000-4000-8000-000000000008', 'Household', 'household', 'Casa e limpeza', 'casa e limpeza', '#8C7BD0', 8),
    ('00000000-0000-4000-8000-000000000009', 'Personal care', 'personal care', 'Higiene pessoal', 'higiene pessoal', '#C95F9A', 9)
)