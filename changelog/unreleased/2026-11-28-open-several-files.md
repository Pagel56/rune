- **An Open dialog can choose several files at once.** `FileDialogs::open_many` and
  `Tx::open_files` return every chosen file in the order the dialog gives them, and an empty list
  when the user cancels. `FileDialogOptions` has a new `multiple` field, so struct literals that
  list every field need `multiple: false` or `..Default::default()`. On Linux the XDG portal is
  asked for `multiple` only by those calls, and a one-file dialog reads only the first file the
  portal returns. A portal choice that names no readable files is now an error rather than a
  cancel. rfd uses `pick_files`. Fixtures: `FileDialogs::scripted_paths` answers with several
  paths; `Runtime::resolve_file_dialog` takes `Some(path)`, `None` or a `Vec` of paths; and a
  script's `file-dialog` event takes `"paths": [...]` as well as `"path"`, exactly one of them.
  `ScriptEvent::FileDialog` now carries a `Vec<PathBuf>` (empty for a cancel).
