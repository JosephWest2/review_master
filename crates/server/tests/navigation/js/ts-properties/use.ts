// entry: ts.mem.namespace-members
import { Imported } from "./types";
enum E { x, y, remote }
interface P { x: number }
//            ^ def prop
class Box { y = 0 }
//          ^ def instance
function f(E: P) { return E.x }
//                          ^ list prop
function g(E: Imported) { return E.remote }
//                                 ^ list remote
function h() { const E = new Box(); return E.y }
//                                           ^ list instance
