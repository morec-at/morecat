use crate::draft::DraftSaved;
use firestore::{FirestoreDb, FirestoreResult};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ArticleEvent {
    DraftSaved {
        title: String,
        body: String,
        sequence: i64,
    },
    #[serde(other)]
    Other,
}

impl ArticleEvent {
    fn into_draft(self, article_id: &str) -> Option<DraftSaved> {
        match self {
            Self::DraftSaved {
                title,
                body,
                sequence,
            } => Some(DraftSaved {
                article_id: article_id.to_owned(),
                title,
                body,
                sequence,
            }),
            Self::Other => None,
        }
    }
}

pub(crate) async fn load_all_histories(db: &FirestoreDb) -> FirestoreResult<Vec<DraftSaved>> {
    let documents = db
        .fluent()
        .select()
        .from("events")
        .all_descendants()
        .query()
        .await?;
    let prefix = format!("{}/articles/", db.get_documents_path());
    let mut events = Vec::new();
    for document in documents {
        // Other collections can also have subcollections named "events".
        let Some(path) = document.name.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = path.split('/');
        if let (Some(article_id), Some("events"), Some(_), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        {
            let event = FirestoreDb::deserialize_doc_to::<ArticleEvent>(&document)?;
            if let Some(draft) = event.into_draft(article_id) {
                events.push(draft);
            }
        }
    }
    events.sort_unstable_by(|a, b| (&a.article_id, a.sequence).cmp(&(&b.article_id, b.sequence)));
    Ok(events)
}

pub async fn load_history(db: &FirestoreDb, article_id: &str) -> FirestoreResult<Vec<DraftSaved>> {
    let events = db
        .fluent()
        .select()
        .from("events")
        .parent(db.parent_path("articles", article_id)?)
        .order(|order| order.fields([order.field("sequence").asc()]))
        .obj::<ArticleEvent>()
        .query()
        .await?;
    Ok(events
        .into_iter()
        .filter_map(|event| event.into_draft(article_id))
        .collect())
}

pub async fn load_draft(
    db: &FirestoreDb,
    article_id: &str,
    sequence: i64,
) -> FirestoreResult<Option<DraftSaved>> {
    let event = db
        .fluent()
        .select()
        .by_id_in("events")
        .parent(db.parent_path("articles", article_id)?)
        .obj::<ArticleEvent>()
        .one(sequence.to_string())
        .await?;

    Ok(event.and_then(|event| event.into_draft(article_id)))
}
