- **A scripted event at an element's key waits for the element.** In a headless run (`--script`,
  one window or `--desktop`), an event whose key names an element that isn't laid out yet, such
  as one showing data an app loads off the main thread, is tried again each frame on the virtual
  clock for up to 2 s, then fails with the same "script: no element with key" message as before.
  That event and every event after it run as many frames late, so the script keeps its order and
  spacing; the run, and its `--tree` and `--snap` snapshot, end as many frames later. An event's
  own `"wait_s"` still waits first, with the clock stopped. Runs whose elements are there on time
  are unchanged.
