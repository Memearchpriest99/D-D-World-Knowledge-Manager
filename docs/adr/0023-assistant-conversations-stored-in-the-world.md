# Assistant conversations are stored in the World file, outside undo, and deleting one scrubs it everywhere

Status: Accepted (DM decision, 2026-12-02). Drafted and built by an agent for Phase 3 ticket 10; the DM accepted it and made restoring the chats a choice.

The Lore Assistant's conversations (ticket 05) are kept per World so the DM can reopen and delete them.

**Where.** Each conversation is one row of a `conversations` table in the World file (schema version 10): a random id that is never reused, created and updated times, a title (the first question, cut short), whether any answer in it read DM Secrets, and the conversation itself as JSON (its secrets toggle and its turns, the same value the assistant is asked with). The World file stays the single source of truth (ADR 0002): moving, copying or sharing a World moves its conversations with it, and nothing about them is kept in the app-data folder. The assistant still sends the whole conversation with each question; the UI saves it after every answer.

**Outside undo and the revision.** Saving and deleting a conversation are written outside the shared write path, like saved hop buttons (ADR 0020 clarification) and embedding vectors: they are not undoable and do not move the World revision. A conversation is a record of questions about the World, not World content. Undoing a lore edit must not bring back or remove a conversation, and a deleted conversation must not come back with Undo, because deleting is how the DM gets rid of a chat that holds secrets. Because the revision does not move, a conversation alone never causes a Checkpoint and does not count as a change in the Restore list.

**Checkpoints and restore.** A Checkpoint is a whole-file copy (ADR 0019), so it holds the conversations as they were when it was taken. When restoring an earlier version the DM chooses what happens to the chats, in the Restore dialog:

- **Keep my current chats** (the default). The World's content is restored and the conversations the World has at that moment are carried into the restored file, so the restore loses no newer conversation and brings back no deleted one.
- **Restore the chats as they were in that version.** The restored file keeps the Checkpoint's conversations: chats started since then are removed, and chats continued since then go back to the turns they had then. The removed chats survive only if the Checkpoint taken just before the restore holds them, which it does only when the World's content changed since the newest Checkpoint (a chat alone does not move the revision), so they can be lost for good.

In both modes a conversation deleted since the Checkpoint does not come back: deleting scrubs it from every Checkpoint (below), so no copy the app can restore still holds it. The dialog says so. The engine takes the choice as an argument of `restore_checkpoint` (`RestoreChats`).

**Deleting really deletes.** Deleting a conversation removes its row from the World file and from every Checkpoint of that World (matched by its id). Both writes run with SQLite's `secure_delete` on, so the freed pages are overwritten with zeros and the text does not linger in the file. If a Checkpoint cannot be scrubbed, the delete reports it instead of claiming success. Copies outside the app's reach are not touched: a World file the DM copied by hand, the `.pre-v7.bak` upgrade copy (older than conversations, so it never holds one) and anything the operating system kept.

**Secrets.** A conversation in which any answer read DM Secrets is marked as such, in the list and in the conversation, and the mark stays even if the toggle is later turned off, because the answers already shown may reveal secrets. The toggle's last state is saved with the conversation, so reopening it resumes with the same setting.

**Logs and the diagnostic bundle.** Saving, listing, opening and deleting log ids, counts, flags and lengths only (ADR 0021); a conversation's title, questions and answers reach the log only with verbose AI logging on. The diagnostic bundle never contains a World file or a Checkpoint, so it never contains a conversation.

**Consequences.** A World file shared with someone else carries its conversations, including ones that read secrets; the DM deletes those first. Chat history grows the World file by a few KB per conversation. Conversations are not searched or embedded.
