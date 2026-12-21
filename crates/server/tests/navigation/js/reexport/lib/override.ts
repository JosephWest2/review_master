export * from "./a";

// A module's own export wins over the same name from `export *`.
export function alpha() {}
//              ^ def own-alpha
