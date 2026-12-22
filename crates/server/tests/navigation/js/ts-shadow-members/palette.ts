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
