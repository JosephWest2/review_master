// entry: c.def.prototype-and-definition-listed
//
// Control: the shape of Qt's qsgsimplerectnode.h, where the one-argument
// overload is an ordinary method declared here and defined elsewhere.
#pragma once
QT_BEGIN_NAMESPACE
class Q_QUICK_EXPORT SimpleRectNode : public GeometryNode
{
public:
    SimpleRectNode(const RectF &rect, const Color &color);
    SimpleRectNode();

    void setRect(const RectF &rect);
//       ^ def simple-one
//       ^ list simple-one, simple-four
    inline void setRect(qreal x, qreal y, qreal w, qreal h) { setRect(RectF(x, y, w, h)); }
//              ^ def simple-four
//              ^ list simple-one, simple-four
//                                                            ^ list simple-one, simple-four
    RectF rect() const;

private:
    FlatColorMaterial m_material;
    void *reserved;
};
QT_END_NAMESPACE
