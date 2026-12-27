use crate::error::CoreError;
use crate::{normalize, now, ComprasCore};
use uuid::Uuid;

#[derive(uniffi::Record, PartialEq, Debug)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub color_hex: String,
}

impl Category {
    pub fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            name: row.get("name")?,
            color_hex: row.get("color_hex")?,
        })
    }
}

#[uniffi::export]
impl ComprasCore {
    /// The categories that aren't deleted, in store order.
    pub fn get_categories(&self) -> Result<Vec<Category>, CoreError> {
        let conn = self.db();

        let mut statement = conn.prepare(
            "SELECT id, name, color_hex
            FROM categories
            WHERE deleted_at IS NULL
            ORDER BY position",
        )?;

        let categories = statement
            .query_map([], Category::from_row)?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(categories)
    }

    /// Fails with `AlreadyExists` if a category that isn't deleted has the same name (normalized)
    pub fn create_category(&self, name: String, color_hex: String) -> Result<Category, CoreError> {
        let conn = self.db();
        let name = name.trim().to_string();
        let normalized_name = normalize(&name);

        let name_taken: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1
                FROM categories
                WHERE normalized_name = ?1
                    AND deleted_at IS NULL
            )",
            rusqlite::params![normalized_name],
            |row| row.get(0),
        )?;

        if name_taken {
            return Err(CoreError::AlreadyExists);
        }

        let id = Uuid::new_v4().to_string();

        conn.execute(
            "INSERT INTO categories
            (id, name, normalized_name, color_hex, position, created_at, updated_at)
            VALUES
            (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(position), 0) + 1 FROM categories), ?5, ?5)",
            rusqlite::params![id, name, normalized_name, color_hex, now()],
        )?;

        Ok(Category {
            id,
            name,
            color_hex,
        })
    }

    /// Fails with `NotFound` if the category is unknown or deleted, and with `AlreadyExists` if
    /// *another* category that isn't deleted has the same name (normalized).
    pub fn update_category(
        &self,
        id: String,
        name: String,
        color_hex: String,
    ) -> Result<Category, CoreError> {
        let conn = self.db();
        let name = name.trim().to_string();
        let normalized_name = normalize(&name);

        let name_taken: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1
                FROM categories
                WHERE id != ?1
                    AND normalized_name = ?2
                    AND deleted_at IS NULL
            )",
            rusqlite::params![id, normalized_name],
            |row| row.get(0),
        )?;

        if name_taken {
            return Err(CoreError::AlreadyExists);
        }

        let changed = conn.execute(
            "UPDATE categories
            SET name = ?1, normalized_name = ?2, color_hex = ?3, updated_at = ?4
            WHERE id = ?5 AND deleted_at IS NULL",
            rusqlite::params![name, normalized_name, color_hex, now(), id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound);
        }

        Ok(Category {
            id,
            name,
            color_hex,
        })
    }

    /// Soft delete: the row stays marked with `deleted_at`.
    /// Items have their category_id removed
    pub fn delete_category(&self, id: String) -> Result<(), CoreError> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let timestamp = now();

        let changed = tx.execute(
            "UPDATE categories
            SET deleted_at = ?1, updated_at = ?1
            WHERE id = ?2 AND deleted_at IS NULL",
            rusqlite::params![timestamp, id],
        )?;

        if changed == 0 {
            return Err(CoreError::NotFound); // `tx` is rolled back (never commited)
        }

        tx.execute(
            "UPDATE items
            SET category_id = NULL, updated_at = ?1
            WHERE category_id = ?2",
            rusqlite::params![timestamp, id],
        )?;

        tx.commit()?;

        Ok(())
    }

    pub fn reorder_categories(&self, ids: Vec<String>) -> Result<(), CoreError> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let timestamp = now();

        for (index, id) in ids.iter().enumerate() {
            let changed = tx.execute(
                "UPDATE categories
                SET position = ?1, updated_at = ?2
                WHERE id = ?3 AND deleted_at IS NULL",
                rusqlite::params![index as i64 + 1, timestamp, id],
            )?;

            if changed == 0 {
                return Err(CoreError::NotFound); // `tx` is dropped without commit: rolled back
            }
        }

        tx.commit()?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::error::CoreError;
    use crate::{normalize, ComprasCore};
    use std::sync::Arc;
    use super::Category;

    /// A core on a fresh in-memory database, holding one category: "Bakery".
    fn core_with_bakery() -> (Arc<ComprasCore>, Category) {
        let core = ComprasCore::init(":memory:".to_string(), "en".into()).unwrap();
        core.db().execute("DELETE FROM categories", []).unwrap();
        let bakery = core.create_category("Bakery".into(), "#C08040".into()).unwrap();

        (core, bakery)
    }

    fn names(core: &ComprasCore) -> Vec<String> {
        core.get_categories()
            .unwrap()
            .into_iter()
            .map(|category| category.name)
            .collect()
    }

    #[test]
    fn create_returns_the_new_category() {
        let (core, bakery) = core_with_bakery();
        let categories = core.get_categories().unwrap();

        assert_eq!(bakery.id.len(), 36);
        assert_eq!(bakery.name, "Bakery");
        assert_eq!(bakery.color_hex, "#C08040");
        assert_eq!(categories.len(), 1);
        assert_eq!(categories[0].id, bakery.id);
    }

    #[test]
    fn lists_in_the_order_they_were_created() {
        let (core, _) = core_with_bakery();
        core.create_category("Frozen".into(), "#C08041".into()).unwrap();
        core.create_category("Drinks".into(), "#C08042".into()).unwrap();

        let names = names(&core);

        assert_eq!(names, ["Bakery", "Frozen", "Drinks"]);
    }

    #[test]
    fn update_changes_the_category() {
        let (core, bakery) = core_with_bakery();

        core.update_category(bakery.id.clone(), "Padaria".into(), "#A12345".into()).unwrap();
        let categories = core.get_categories().unwrap();

        assert_eq!(categories.len(), 1);
        assert_eq!(categories[0].id, bakery.id);
        assert_eq!(categories[0].name, "Padaria");
        assert_eq!(categories[0].color_hex, "#A12345");
    }

    #[test]
    fn delete_hides_the_category_but_keeps_the_row() {
        let (core, bakery) = core_with_bakery();

        core.delete_category(bakery.id).unwrap();
        let rows: i64 = core
            .db()
            .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .unwrap();

        assert!(core.get_categories().unwrap().is_empty());
        assert_eq!(rows, 1, "a soft delete keeps the row");
    }

    #[test]
    fn deleted_and_unknown_ids_are_not_found() {
        let (core, bakery) = core_with_bakery();
        core.delete_category(bakery.id.clone()).unwrap();

        for id in [bakery.id, "nope".to_string()] {
            let update = core.update_category(id.clone(), "X".into(), "#012345".into());
            assert!(matches!(update, Err(CoreError::NotFound)));

            let delete = core.delete_category(id);
            assert!(matches!(delete, Err(CoreError::NotFound)));
        }

        let rows: i64 = core
            .db()
            .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .unwrap();

        assert!(core.get_categories().unwrap().is_empty());
        assert_eq!(rows, 1, "a soft delete keeps the row");
    }

    #[test]
    fn reorder_sets_the_new_store_order() {
        let (core, bakery) = core_with_bakery();
        let frozen = core.create_category("Frozen".into(), "#C08041".into()).unwrap();
        let drinks = core.create_category("Drinks".into(), "#C08042".into()).unwrap();

        core.reorder_categories(vec![drinks.id, bakery.id, frozen.id]).unwrap();

        let names = names(&core);

        assert_eq!(names, ["Drinks", "Bakery", "Frozen"]);
    }

    #[test]
    fn reorder_with_an_unknown_id_changes_nothing() {
        let (core, bakery) = core_with_bakery();
        let frozen = core.create_category("Frozen".into(), "#C08041".into()).unwrap();

        let reorder = core.reorder_categories(vec![frozen.id, "nope".into(), bakery.id]);
        let names = names(&core);

        assert!(matches!(reorder, Err(CoreError::NotFound)));
        assert_eq!(names, ["Bakery", "Frozen"], "rolled back");
    }

    #[test]
    fn a_new_database_starts_with_the_defaults_in_portuguese() {
        let core = ComprasCore::init(":memory:".into(), "pt".into()).unwrap();
        let categories = core.get_categories().unwrap();

        assert_eq!(categories.len(), 9);
        assert_eq!(categories[0].id, "00000000-0000-4000-8000-000000000001");
        assert_eq!(categories[0].name, "Frutas e legumes");
        assert_eq!(categories[8].name, "Higiene pessoal");
    }

    #[test]
    fn other_languages_get_the_defaults_in_english() {
        let core = ComprasCore::init(":memory:".into(), "de".into()).unwrap();

        assert_eq!(core.get_categories().unwrap()[0].name, "Fruit & veg");
    }

    #[test]
    fn defaults_are_never_created_again() {
        let core = ComprasCore::init(":memory:".into(), "pt".into()).unwrap();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        core.delete_category(bakery).unwrap();

        ComprasCore::run_migrations(&mut core.db(), "en").unwrap(); // what every later launch does
        
        assert_eq!(core.get_categories().unwrap().len(), 8, "Bakery stays deleted");
    }

    #[test]
    fn default_categories_have_their_normalized_names() {
        for language in ["en", "pt"] {
            let core = ComprasCore::init(":memory:".into(), language.into()).unwrap();
            let conn = core.db();
            let mut statement = conn
                .prepare("SELECT name, normalized_name FROM categories")
                .unwrap();

            let rows: Vec<(String, String)> = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();

            assert_eq!(rows.len(), 9);

            for (name, normalized_name) in rows {
                assert_eq!(normalized_name, normalize(&name), "{language}: {name}");
            }
        }
    }

    #[test]
    fn names_are_unique_ignoring_case_accents_and_spaces() {
        let (core, _) = core_with_bakery();
        let dairy = core.create_category(" Laticínios ".into(), "#C08041".into()).unwrap();

        assert_eq!(dairy.name, "Laticínios", "no spaces around the name");

        for name in ["BAKERY", " laticinios "] {
            let create = core.create_category(name.into(), "#C08042".into());

            assert!(matches!(create, Err(CoreError::AlreadyExists)), "{name}");
        }
    }

    #[test]
    fn renaming_to_a_taken_name_fails_but_a_category_keeps_its_own() {
        let (core, bakery) = core_with_bakery();
        let frozen = core.create_category("Frozen".into(), "#C08041".into()).unwrap();

        let rename = core.update_category(frozen.id, "bakery".into(), "#C08041".into());
        let recolor = core.update_category(bakery.id, "BAKERY".into(), "#A12345".into());

        assert!(matches!(rename, Err(CoreError::AlreadyExists)));
        assert!(recolor.is_ok(), "its own name doesn't count");
    }

    #[test]
    fn a_renamed_category_frees_its_old_name() {
        let (core, bakery) = core_with_bakery();
        core.update_category(bakery.id, "Padaria".into(), "#C08040".into()).unwrap();

        let old_name = core.create_category("Bakery".into(), "#C08041".into());
        let new_name = core.create_category("padaria".into(), "#C08042".into());

        assert!(old_name.is_ok(), "the old name is free");
        assert!(matches!(new_name, Err(CoreError::AlreadyExists)), "the new name is taken");
    }

    #[test]
    fn a_deleted_category_frees_its_name() {
        let (core, bakery) = core_with_bakery();
        core.delete_category(bakery.id).unwrap();

        let new_bakery = core.create_category("Bakery".into(), "#C08040".into());

        assert!(new_bakery.is_ok());
    }
}