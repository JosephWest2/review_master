// entry: cs.def.primary-constructor-more-uses
//
// A primary-constructor parameter is in scope in every part of a partial type.
namespace App;

partial class Tray(int seconds) {
    //                 ^ def seconds
    int Own() => seconds;
    //           ^ jump seconds
}
