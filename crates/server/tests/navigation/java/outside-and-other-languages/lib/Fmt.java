package lib;

public @interface Fmt {
    Style style() default Style.A;

    enum Style { A, B }
    //   ^ def fmt-style
}
