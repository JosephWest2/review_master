// entry: c.def.prototype-and-definition-listed
//
// Control: a C++ header with no `::` in it, which the C grammar reads (the
// shape of Qt's qsgrectanglenode.h). The overloads take different
// parameters, so they are two functions and each use stays a list.
#pragma once
#define Q_QUICK_EXPORT __attribute__((visibility("default")))
QT_BEGIN_NAMESPACE
class Q_QUICK_EXPORT RectNode : public GeometryNode
{
public:
    ~RectNode() override = default;

    virtual void setRect(const RectF &rect) = 0;
//               ^ def rect-one
//               ^ list rect-one, rect-four
    inline void setRect(qreal x, qreal y, qreal w, qreal h) { setRect(RectF(x, y, w, h)); }
//              ^ def rect-four
//              ^ list rect-one, rect-four
//                                                            ^ list rect-one, rect-four
    virtual RectF rect() const = 0;
};
QT_END_NAMESPACE
