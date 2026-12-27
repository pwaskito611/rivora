# Changelog

## Unreleased

- Added pipeline stages, fallible result handling, validation, tracing, lazy
  chunking, chaining, and sink support.
- Added `QueryError::InvalidChunkSize`. `QueryError` is an exhaustive public
  enum, so downstream exhaustive matches must handle this new variant.
- Set the minimum supported Rust version to 1.88, which stabilizes the
  let-chain syntax used by the join implementation.
- Removed the misleading `Profile::source_elements` field. Use
  `Profile::traversed_elements` for the final pipeline's output count and
  `Trace` for per-stage item statistics.
