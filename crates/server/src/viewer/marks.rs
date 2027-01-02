//! The changed files of a comparison that the person has read.
use super::*;
use serde_json::json;

#[derive(Deserialize)]
struct Mark {
    path: String,
    read: bool,
}

impl Api {
    /// The marked files of a comparison, after changing one of them if `mark` says so.
    pub(crate) async fn read_files(&self, mut input: Value) -> Result<Value> {
        let fields = input
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a JSON object"))?;
        let mark: Option<Mark> = from_page(fields.remove("mark").unwrap_or_default())?;
        let (scope, revision) = self.viewer_subject(fields).await?;
        let permit = self.viewer.capacity.clone().acquire_owned().await;
        let permit = permit.map_err(|_| Error::Panic)?;
        let code = self.code.clone();
        let (paths, ids, mark) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = code.reader(&scope).map_err(read_error)?;
            with_view(&reader, &revision, |view| {
                let id = |path: &str| {
                    let id = view.change_id(path)?;
                    Some(*blake3::hash(id.as_bytes()).as_bytes())
                };
                let changes = view.changed_paths();
                let mark = mark
                    .map(|Mark { path, read }| {
                        let path = view.canonical(&path);
                        if !changes.is_some_and(|c| c.contains_key(path)) {
                            return Err(invalid("This file has not changed"));
                        }
                        let id = id(path).ok_or_else(|| {
                            invalid("This file may have changed without a sign of it, so it cannot be marked as read")
                        })?;
                        Ok((id, read))
                    })
                    .transpose()?;
                let paths: Vec<_> = changes.into_iter().flat_map(|c| c.keys().cloned()).collect();
                let ids = paths.iter().map(|path| id(path)).collect();
                Ok((paths, ids, mark))
            })
        })
        .await
        .map_err(|_| Error::Panic)??;
        if let Some((id, read)) = mark {
            self.store.mark_change(id, read).await?;
            self.viewer.marks.send_modify(|n| *n += 1);
        }
        // Taken first, so that a window hears of a mark which this answer lacks.
        let version = *self.viewer.marks.borrow();
        let total = paths.len();
        let read = self.store.read_changes(ids).await?;
        let files = paths.into_iter().zip(read).filter(|(_, read)| *read);
        let files: Vec<_> = files.map(|(path, _)| path).collect();
        Ok(json!({"files":files,"total":total,"version":version}))
    }
}
