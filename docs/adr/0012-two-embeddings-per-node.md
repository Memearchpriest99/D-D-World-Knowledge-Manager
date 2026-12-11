# Each Node has two embeddings: with and without DM Secrets

status: pending

Node vectors are built twice: a public one from title + hook + traits, and a full one that also includes DM Secrets. Retrieval searches the public index unless the user ticks "include secrets" for that call, so secrets cannot surface through semantic search by accident. Both are regenerated in the background after a short idle debounce when a Node's content changes. The cost is double the embedding work and storage.
