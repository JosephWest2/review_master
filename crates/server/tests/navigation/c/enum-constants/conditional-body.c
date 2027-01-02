// entry: c.def.enum-constants
//
// Enum constants under #if lines inside the enum body, as in OpenSSL, are
// enum constants all the same, even where the grammar misreads the nesting.
typedef enum HELPLIST_CHOICE {
    OPT_COMMON,
    //^ def common
    OPT_SELECT_NAME,
#if !defined(OPENSSL_NO_TLS1_3) || !defined(OPENSSL_NO_TLS1_2)
    OPT_ALL_TLS_GROUPS,
    OPT_TLS_GROUPS,
#if !defined(OPENSSL_NO_TLS1_2)
    OPT_TLS1_2,
    //^ def tls12
#endif
#if !defined(OPENSSL_NO_TLS1_3)
    OPT_TLS1_3,
#endif
#endif
    OPT_PROV_ENUM
} HELPLIST_CHOICE;

int choose(int o) { return o == OPT_TLS1_2 || o == OPT_COMMON; }
//                              ^ jump tls12
//                                                 ^ jump common
