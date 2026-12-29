// entry: js.def.parameters-catch-patterns
// Reduced from Effect's dateTime.ts: a call is read as a signature.
const isDateTimeArgs = (args: IArguments) => isDateTime(args[0])
//    ^ def is-args
export const isTimeZone = (u: unknown): u is DateTime.TimeZone => Predicate.hasProperty(u, TimeZoneTypeId)
  <A extends DateTime.DateTime>(self: A, f: (date: Date) => void, options?: {
  }): A
} = dual(isDateTimeArgs, (self: DateTime.DateTime, f: (date: Date) => void, options?: {
//       ^ jump is-args
