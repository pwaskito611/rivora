# Changelog

## Unreleased

- Added pipeline stages, fallible result handling, validation, tracing, lazy
  chunking, chaining, and sink support.
- Added `QueryError::InvalidChunkSize`. `QueryError` is an exhaustive public
  enum, so downstream exhaustive matches must handle this new variant.
