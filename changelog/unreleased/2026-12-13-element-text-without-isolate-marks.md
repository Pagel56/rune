- `Runtime::elements`: a text element's `text` leaves out the marks of its isolates (`El::isolate`,
  and the runs Markdown isolates: references like `#5`, flags, paths), as drawing and copying do,
  so `Event body #5` reads as written rather than with an LRI and PDI around `#5`.
