export function real() {}

// An export inside a module declaration belongs to that module.
declare module "./other" {
  export { real as fake };
}
