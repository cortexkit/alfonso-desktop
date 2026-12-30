# A project folder that didn't fit into the last backup

Recorded from the real handler of the next Backup and Restore version (after 0.1.3); not public yet.

- `sentence` is ready to show. It names one folder, file or project.
- `lastSavedAt` (Unix milliseconds) stands beside it when an uploaded backup that can still be restored has the folder. It is the
  time at which the folder was read, not the time of the last backup. It is missing if there is no such backup or this computer can't
  tell. Then say nothing about a time; don't write "never saved".
- The member can come and go while the sentence stays the same. `backup.watch` sends each change.
- Older versions send neither this sentence nor the member.
