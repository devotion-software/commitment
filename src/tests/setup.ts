import '@testing-library/jest-dom';

// Mock the Tauri invoke API so unit tests never make real IPC calls.
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

// Mock the Tauri event API used by the file-watcher / background pipelines.
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
  emit: vi.fn().mockResolvedValue(undefined),
}));
