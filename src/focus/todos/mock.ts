// Sample data for the interface in a plain browser.
export function mockTodos(command: string, _args?: Record<string, unknown>): unknown {
  throw new Error(`${command} has no sample data`);
}
