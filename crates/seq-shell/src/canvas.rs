//! The Canvas commands (docs/canvas-plan.md slice 1): a project's items in its order, one item with its body, add, remove
//! and reorder. The store does the work (`sequence_core::canvas`); the person is the author of everything added here.
use crate::{blocking, e, Api, R};
use sequence_core::canvas::CanvasItem;

impl Api {
    pub async fn canvas_list(&self, project: String) -> R<Vec<CanvasItem>> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .canvas_list(&project)
                .map_err(e)
        })
        .await
    }

    pub async fn canvas_item(&self, id: i64) -> R<Option<CanvasItem>> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .canvas_item(id)
                .map_err(e)
        })
        .await
    }

    pub async fn canvas_add(
        &self,
        project: String,
        kind: String,
        title: String,
        body: String,
        preview: Option<String>,
    ) -> R<CanvasItem> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .canvas_add(
                    &project,
                    &kind,
                    &title,
                    &body,
                    preview.as_deref().unwrap_or(""),
                    "me",
                )
                .map_err(e)
        })
        .await
    }

    pub async fn canvas_remove(&self, id: i64) -> R<bool> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .canvas_remove(id)
                .map_err(e)
        })
        .await
    }

    pub async fn canvas_reorder(&self, project: String, ids: Vec<i64>) -> R<()> {
        let store = self.store.clone();
        blocking(move || {
            store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .canvas_reorder(&project, &ids)
                .map_err(e)
        })
        .await
    }
}
