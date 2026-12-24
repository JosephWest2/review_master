// entry: ts.def.type-level-declarations
// Reduced from Effect's Chat.ts: the second list declares its own Options.
export interface Chat {
    <Options extends NoExcessProperties<StreamTextOptions<{}>, Options>>(
    //  ^ def first-options
    ): Stream.Stream<
      LanguageModel.LanguageModel | LanguageModel.ExtractServices<Options>
    >
      const Options extends NoExcessProperties<
      //       ^ list first-options
    ): Stream.Stream<
    >
