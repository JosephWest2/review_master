// entry: c.def.declaration-name-vs-variable
//
// A function's own name is its declaration, even when a parameter has the
// same name (OpenSSL's `keep_alive(int keep_alive, ...)`, Linux's
// `max_vruntime(u64 max_vruntime, u64 vruntime)`).
static int keep_alive(int keep_alive, int body_type)
//         ^ def fn
//         ^ jump fn
//                        ^ def param
{
    return keep_alive + body_type;
    //     ^ jump param
}

int main(void) { return keep_alive(1, 2); }
//                      ^ jump fn
