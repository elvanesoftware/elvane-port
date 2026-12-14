// The error the backend sends to the UI (see src-tauri/src/error.rs).
// `type` is the snake_case variant name, e.g. "auth" or "device_coms".
// Plain-word titles and fixes come from friendlyError() in friendlyErrors.ts.
export type AppError = {
  type: string;
  message: string;
};
