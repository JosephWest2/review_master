// entry: ts.mem.namespace-members
enum Color { Red }
function paint() {
  const Color = { Red: 1 };
  return Color.Red;
  //           ^ nothing
}
interface Unrelated { Red: number }
const extra = Color.Blue;
//                  ^ list blue
class entry { title = "book" }
//            ^ def title
function read() {
  const entry = {};
  return entry.title;
  //           ^ list title
}
function typed(Color: { Blue: number }) {
  return Color.Red;
  //           ^ nothing
}
