// entry: c.def.prototype-and-definition-listed
//
// Control: the shape of Qt's qtldurl_p.h, a C++ header with no `::` and no
// class. An exported function and an inline overload that calls it take
// different parameters, so each use stays a list.
#pragma once
QT_REQUIRE_CONFIG(topleveldomain);
QT_BEGIN_NAMESPACE
EXPORT bool isTld(StringView domain);
//          ^ def tld-view
//          ^ list tld-view, tld-string
inline bool isTld(const String &domain)
//          ^ def tld-string
//          ^ list tld-view, tld-string
{
    return isTld(toView(domain));
//         ^ list tld-view, tld-string
}
QT_END_NAMESPACE
