// entry: cs.def.primary-constructor-more-uses
namespace App;

partial class Tray {
    int Smoke() => seconds;
    //             ^ jump seconds; known failure: gets nothing
}
