# One SQLite file per World is the only source of truth

status: completed

Each World is one self-contained SQLite file holding the graph, full-text index and (later) vector embeddings, with no sidecar files or external database, so worlds can be moved, backed up and shared as a single file. Reference images are stored as paths or URLs, never blobs. The default worlds folder lives in the OS app-data directory, and any `.world` file can be opened from anywhere via a file picker.
