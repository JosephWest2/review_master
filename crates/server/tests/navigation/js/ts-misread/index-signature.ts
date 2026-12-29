// entry: ts.def.type-level-declarations
// Reduced from Prisma's Extensions.ts: a key is no use of the mapped type's.
export type DynamicModelExtensionArgs<
> = {
  [Key in keyof M_]:
      & { [Key: symbol]: {} }
      //    ^ nothing
