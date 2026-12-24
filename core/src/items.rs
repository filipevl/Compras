use rusqlite::Connection;
use crate::error::CoreError;
use crate::{normalize, now, ComprasCore};
use uuid::Uuid;

#[derive(uniffi::Record, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub category_id: Option<String>,
}

#[uniffi::export]
impl ComprasCore {
    /// Fails with `NotFound` if the category is unknown or deleted,
    /// and with `AlreadyExists` if an item that isn't deleted has the same name (normalized)
    pub fn create_item(
        &self,
        name: String,
        category_id: Option<String>,
    ) -> Result<Item, CoreError> {
        let conn = self.db();
        let name = name.trim().to_string();
        let normalized_name = normalize(&name);

        if let Some(category_id) = &category_id {
            if !category_exists(&conn, category_id)? {
                return Err(CoreError::NotFound);
            }
        }

        let taken: bool = conn.query_row(
            "SELECT EXISTS (
                SELECT 1
                FROM items
                WHERE normalized_name = ?1
                    AND deleted_at IS NULL
            )",
            rusqlite::params![normalized_name],
            |row| row.get(0),
        )?;

        if taken {
            return Err(CoreError::AlreadyExists);
        }

        let id = Uuid::new_v4().to_string();

        conn.execute(
            "INSERT INTO items
            (id, name, normalized_name, category_id, needed, created_at, updated_at)
            VALUES
            (?1, ?2, ?3, ?4, TRUE, ?5, ?5)",
            rusqlite::params![id, name, normalized_name, category_id, now()],
        )?;

        Ok(Item {
            id,
            name,
            category_id,
        })
    }
}

fn category_exists(conn: &Connection, category_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (
            SELECT 1
            FROM categories
            WHERE id = ?1
                AND deleted_at IS NULL
        )",
        rusqlite::params![category_id],
        |row| row.get(0),
    )
}

#[cfg(test)]
mod tests {
    use crate::error::CoreError;
    use crate::ComprasCore;
    use std::sync::Arc;

    fn new_core() -> Arc<ComprasCore> {
        ComprasCore::init(":memory:".into(), "en".into()).unwrap()
    }

    #[test]
    fn create_returns_the_new_item() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();

        let bread = core
            .create_item(" Bread ".into(), Some(bakery.clone()))
            .unwrap();

        assert_eq!(bread.id.len(), 36);
        assert_eq!(bread.name, "Bread", "no spaces around the name");
        assert_eq!(bread.category_id, Some(bakery));
    }

    #[test]
    fn a_new_item_is_on_the_list() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        let needed: bool = core
            .db()
            .query_row(
                "SELECT needed FROM items WHERE id = ?1",
                rusqlite::params![milk.id],
                |row| row.get(0),
            )
            .unwrap();

        assert!(needed);
    }

    #[test]
    fn deleted_and_unknown_categories_are_not_found() {
        let core = new_core();
        let bakery = core.get_categories().unwrap()[1].id.clone();
        core.delete_category(bakery.clone()).unwrap();

        for category_id in [bakery, "nope".to_string()] {
            let create = core.create_item("Bread".into(), Some(category_id));

            assert!(matches!(create, Err(CoreError::NotFound)));
        }
    }

    #[test]
    fn names_are_compared_ignoring_case_accents_and_spaces() {
        let core = new_core();
        core.create_item("Açúcar mascavado".into(), None).unwrap();

        let duplicates = [
            "açúcar mascavado",
            " ACUCAR Mascavado ",
            "Ac\u{327}u\u{301}car mascavado", // accents as separate marks, as pasted text can be
        ];

        for name in duplicates {
            let duplicate = core.create_item(name.into(), None);

            assert!(matches!(duplicate, Err(CoreError::AlreadyExists)), "{name}");
        }
    }

    #[test]
    fn a_deleted_items_name_can_be_used_again() {
        let core = new_core();
        let milk = core.create_item("Milk".into(), None).unwrap();

        // A soft delete by hand, until delete_item exists.
        core.db()
            .execute(
                "UPDATE items SET deleted_at = 1 WHERE id = ?1",
                rusqlite::params![milk.id],
            )
            .unwrap();

        let new_milk = core.create_item("Milk".into(), None).unwrap();

        assert_ne!(new_milk.id, milk.id);
    }
}
