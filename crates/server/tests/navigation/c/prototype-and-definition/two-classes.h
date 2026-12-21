// entry: c.def.prototype-and-definition-listed
//
// Control: wxWidgets' wx/dc.h, a C++ header with no `::` outside comments,
// reduced to the lines the C grammar's error recovery needs; the bare blocks
// are method bodies whose first lines were removed. The class bodies are read
// as blocks, and the methods of two classes that take the same parameters
// are not one function, so each stays a list.
{
};
class WXDLLIMPEXP_CORE wxDCImpl: public wxObject
{
    virtual void SetLogicalScale(double x, double y);
//               ^ def impl-scale
//               ^ list impl-scale, dc-scale
    {
    }
    {
    }
    virtual bool DoFloodFill(wxCoord x, wxCoord y, const wxColour& col,
                     wxPolygonFillMode fillStyle );
    wxRect GetLogicalArea() const;
    wxDECLARE_ABSTRACT_CLASS(wxDCImpl);
};
class WXDLLIMPEXP_CORE wxDC : public wxObject
{
    {
    }
    {
    }
    void GetMultiLineTextExtent(const wxString& string,
                                        const wxFont *font = NULL) const
    {
            *h = r.height;
    }
    void SetLogicalScale(double x, double y) { m_pimpl->SetLogicalScale( x, y ); }
//       ^ def dc-scale
//       ^ list impl-scale, dc-scale
};
