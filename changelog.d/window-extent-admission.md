- Guard Windows physical window sizes against the current render-device limit
  before input, camera setup and the client's explicit size writes, recovering a
  safe prior size or bounded default. Preserve ordinary resizing and minimized
  zero sizes. Other backends and arbitrary later field writes retain their
  existing behavior pending separate synchronization review.
