// entry: all.def.skipped-file-marks-side-incomplete
//
// The index skips Skipped.cs (its last line is too long), which holds another
// part of the partial class Widget. `W` is not spelled there, but the alias
// names Widget, which is, so a use of W is a list.
using W = Shop.Widget;
using G = Shop.Gadget;

namespace App;

class Use {
    private W w;
    //      ^ list widget
    private G g;
    //      ^ jump gadget
}
