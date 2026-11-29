- **Every row of a virtual list is reachable by keyboard and by assistive technology, built or
  not.** Tab and Shift+Tab go on into rows outside the mounted window as through a plain list:
  the next row is revealed, which builds it, and its first control (its last, going back) takes
  focus. Rows without a control are passed for the next, up to 32, before Tab goes past the
  list. The accessibility tree holds a node for every row: a row outside the window is a list
  item with its place in the list and no box until it is built, named by the new
  `El::virtual_row_label` (read at layout when the keys or `El::virtual_rows_version` change),
  and focusing, clicking or asking to see one builds the row (focusing moves into a control of
  that row). A built row tells its place and the list's size as an unbuilt one does. Trees of
  virtual lists now have these extra row nodes, so tests that count a list's nodes see them.
  `Tx::scroll_into_view` also takes a virtual list's full element path followed by a row's key,
  which names that list's row even where the list itself has no key.
