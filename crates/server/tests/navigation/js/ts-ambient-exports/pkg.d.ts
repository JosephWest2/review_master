// entry: ts.mem.namespace-members
declare module "pkg" {
  export default class A {}
  class B {}
  export { B as A };
}
