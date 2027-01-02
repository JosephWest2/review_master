// entry: ts.def.abstract-class-not-a-definition
abstract class A {
  constructor() {}
//^ def base
  clone() { return new (this.constructor as any)() }
  //                         ^ list base, derived
}
class B extends A {
  constructor() { super() }
//^ def derived
  copy() { return new (this.constructor as any)() }
  //                        ^ list base, derived
}
