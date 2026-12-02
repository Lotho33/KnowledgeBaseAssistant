import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';

/// Colore di base dell'app (indaco).
const kSeed = Color(0xFF4F5BD5);

/// Raggi usati in tutta l'interfaccia.
const kRadiusS = 8.0;
const kRadius = 12.0;
const kRadiusL = 18.0;

ThemeData buildTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  final base = ColorScheme.fromSeed(
    seedColor: kSeed,
    brightness: brightness,
    dynamicSchemeVariant: DynamicSchemeVariant.tonalSpot,
  );
  // Superfici neutre (grigio ardesia) invece dei toni lilla di default.
  final scheme = dark
      ? base.copyWith(
          surface: const Color(0xFF111318),
          surfaceContainerLowest: const Color(0xFF0C0E12),
          surfaceContainerLow: const Color(0xFF16191F),
          surfaceContainer: const Color(0xFF1B1E25),
          surfaceContainerHigh: const Color(0xFF22262E),
          surfaceContainerHighest: const Color(0xFF2A2E37),
          onSurface: const Color(0xFFE4E6EB),
          onSurfaceVariant: const Color(0xFFA3A8B4),
          outline: const Color(0xFF4A505C),
          outlineVariant: const Color(0xFF2E333C),
          primary: const Color(0xFF9AA5FF),
          onPrimary: const Color(0xFF151B5C),
          primaryContainer: const Color(0xFF2E3680),
          onPrimaryContainer: const Color(0xFFDDE0FF),
        )
      : base.copyWith(
          surface: const Color(0xFFF6F7F9),
          surfaceContainerLowest: Colors.white,
          surfaceContainerLow: const Color(0xFFFFFFFF),
          surfaceContainer: const Color(0xFFF0F1F4),
          surfaceContainerHigh: const Color(0xFFE9EBEF),
          surfaceContainerHighest: const Color(0xFFE2E5EA),
          onSurface: const Color(0xFF1A1D23),
          onSurfaceVariant: const Color(0xFF5B616E),
          outline: const Color(0xFFB9BEC8),
          outlineVariant: const Color(0xFFE1E4E9),
          primary: const Color(0xFF4451C9),
          onPrimary: Colors.white,
          primaryContainer: const Color(0xFFE3E6FF),
          onPrimaryContainer: const Color(0xFF1B2380),
        );

  final shape = RoundedRectangleBorder(
    borderRadius: BorderRadius.circular(kRadius),
  );
  final menuStyle = MenuStyle(
    backgroundColor: WidgetStatePropertyAll(scheme.surfaceContainerHigh),
    surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
    elevation: const WidgetStatePropertyAll(8),
    shadowColor: WidgetStatePropertyAll(
      Colors.black.withValues(alpha: dark ? 0.5 : 0.18),
    ),
    padding: const WidgetStatePropertyAll(EdgeInsets.all(6)),
    shape: WidgetStatePropertyAll(
      RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(kRadius),
        side: BorderSide(color: scheme.outlineVariant),
      ),
    ),
  );
  OutlineInputBorder border(Color c, [double w = 1]) => OutlineInputBorder(
    borderRadius: BorderRadius.circular(kRadius),
    borderSide: BorderSide(color: c, width: w),
  );

  final textTheme = Typography.material2021(platform: TargetPlatform.linux)
      .englishLike
      .apply(fontFamily: 'Inter');

  return ThemeData(
    useMaterial3: true,
    brightness: brightness,
    colorScheme: scheme,
    fontFamily: 'Inter',
    textTheme: textTheme
        .copyWith(
          headlineSmall: textTheme.headlineSmall?.copyWith(
            fontWeight: FontWeight.w700,
            letterSpacing: -0.4,
          ),
          titleLarge: textTheme.titleLarge?.copyWith(
            fontWeight: FontWeight.w600,
            letterSpacing: -0.2,
          ),
          titleMedium: textTheme.titleMedium?.copyWith(
            fontWeight: FontWeight.w600,
          ),
        )
        .apply(bodyColor: scheme.onSurface, displayColor: scheme.onSurface),
    scaffoldBackgroundColor: scheme.surface,
    visualDensity: VisualDensity.standard,
    splashFactory: InkSparkle.splashFactory,
    dividerTheme: DividerThemeData(color: scheme.outlineVariant, space: 1),
    cardTheme: CardThemeData(
      elevation: 0,
      margin: EdgeInsets.zero,
      color: scheme.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(kRadiusL),
        side: BorderSide(color: scheme.outlineVariant),
      ),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: dark ? scheme.surfaceContainer : scheme.surfaceContainerLowest,
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
      border: border(scheme.outlineVariant),
      enabledBorder: border(scheme.outlineVariant),
      focusedBorder: border(scheme.primary, 1.6),
      disabledBorder: border(scheme.outlineVariant.withValues(alpha: 0.5)),
      errorBorder: border(scheme.error),
      hintStyle: TextStyle(color: scheme.onSurfaceVariant),
    ),
    menuTheme: MenuThemeData(style: menuStyle),
    dropdownMenuTheme: DropdownMenuThemeData(
      menuStyle: menuStyle,
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: dark
            ? scheme.surfaceContainer
            : scheme.surfaceContainerLowest,
        border: border(scheme.outlineVariant),
        enabledBorder: border(scheme.outlineVariant),
        focusedBorder: border(scheme.primary, 1.6),
      ),
    ),
    menuButtonTheme: MenuButtonThemeData(
      style: ButtonStyle(
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(borderRadius: BorderRadius.circular(kRadiusS)),
        ),
        padding: const WidgetStatePropertyAll(
          EdgeInsets.symmetric(horizontal: 12, vertical: 10),
        ),
        minimumSize: const WidgetStatePropertyAll(Size(180, 42)),
      ),
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: scheme.surfaceContainerHigh,
      surfaceTintColor: Colors.transparent,
      elevation: 8,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(kRadius),
        side: BorderSide(color: scheme.outlineVariant),
      ),
      menuPadding: const EdgeInsets.all(6),
    ),
    navigationRailTheme: NavigationRailThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      indicatorColor: scheme.primaryContainer,
      indicatorShape: shape,
      selectedIconTheme: IconThemeData(color: scheme.onPrimaryContainer),
      unselectedIconTheme: IconThemeData(color: scheme.onSurfaceVariant),
      selectedLabelTextStyle: TextStyle(
        fontFamily: 'Inter',
        fontSize: 12,
        fontWeight: FontWeight.w600,
        color: scheme.onSurface,
      ),
      unselectedLabelTextStyle: TextStyle(
        fontFamily: 'Inter',
        fontSize: 12,
        color: scheme.onSurfaceVariant,
      ),
    ),
    listTileTheme: ListTileThemeData(
      shape: shape,
      selectedTileColor: scheme.primaryContainer.withValues(alpha: 0.6),
      selectedColor: scheme.onPrimaryContainer,
    ),
    chipTheme: ChipThemeData(
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(999),
        side: BorderSide(color: scheme.outlineVariant),
      ),
      backgroundColor: scheme.surfaceContainerLow,
      side: BorderSide(color: scheme.outlineVariant),
      labelStyle: TextStyle(fontFamily: 'Inter', color: scheme.onSurface),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        shape: shape,
        padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 14),
        textStyle: const TextStyle(
          fontFamily: 'Inter',
          fontWeight: FontWeight.w600,
        ),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        shape: shape,
        side: BorderSide(color: scheme.outlineVariant),
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(shape: shape),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: IconButton.styleFrom(
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(kRadiusS),
        ),
      ),
    ),
    segmentedButtonTheme: SegmentedButtonThemeData(
      style: SegmentedButton.styleFrom(
        shape: shape,
        side: BorderSide(color: scheme.outlineVariant),
      ),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(22)),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      width: 560,
      shape: shape,
    ),
    tooltipTheme: TooltipThemeData(
      waitDuration: const Duration(milliseconds: 400),
      decoration: BoxDecoration(
        color: dark ? const Color(0xFF3A3F4A) : const Color(0xFF2A2E37),
        borderRadius: BorderRadius.circular(kRadiusS),
      ),
      textStyle: const TextStyle(
        fontFamily: 'Inter',
        color: Colors.white,
        fontSize: 12,
      ),
    ),
    scrollbarTheme: ScrollbarThemeData(
      thickness: const WidgetStatePropertyAll(6),
      radius: const Radius.circular(6),
      thumbColor: WidgetStatePropertyAll(scheme.outline.withValues(alpha: 0.5)),
    ),
    switchTheme: SwitchThemeData(
      thumbIcon: WidgetStateProperty.resolveWith(
        (s) => s.contains(WidgetState.selected)
            ? const Icon(Icons.check, size: 14)
            : null,
      ),
    ),
  );
}

/// Stili Markdown espliciti: flutter_markdown_plus legge il tema di
/// package:flutter/material, non quello dell'app, quindi ogni stile deve
/// avere il proprio colore (altrimenti in modalità scura il testo resta scuro).
MarkdownStyleSheet markdownStyle(ThemeData theme, {double scale = 1}) {
  final c = theme.colorScheme;
  final t = theme.textTheme;
  final body = (t.bodyLarge ?? const TextStyle()).copyWith(
    color: c.onSurface,
    height: 1.55,
    fontSize: 15 * scale,
  );
  TextStyle h(double size) => body.copyWith(
    fontSize: size * scale,
    fontWeight: FontWeight.w700,
    height: 1.3,
    letterSpacing: -0.2,
  );
  return MarkdownStyleSheet(
    p: body,
    pPadding: EdgeInsets.zero,
    a: body.copyWith(
      color: c.primary,
      fontWeight: FontWeight.w600,
      decoration: TextDecoration.none,
    ),
    strong: body.copyWith(fontWeight: FontWeight.w700),
    em: body.copyWith(fontStyle: FontStyle.italic),
    del: body.copyWith(decoration: TextDecoration.lineThrough),
    h1: h(22),
    h2: h(19),
    h3: h(17),
    h4: h(16),
    h5: h(15),
    h6: h(15),
    h1Padding: const EdgeInsets.only(top: 8),
    h2Padding: const EdgeInsets.only(top: 6),
    h3Padding: const EdgeInsets.only(top: 4),
    h4Padding: EdgeInsets.zero,
    h5Padding: EdgeInsets.zero,
    h6Padding: EdgeInsets.zero,
    listBullet: body.copyWith(color: c.onSurfaceVariant),
    listIndent: 24,
    listBulletPadding: const EdgeInsets.only(right: 6),
    blockSpacing: 10,
    blockquote: body.copyWith(color: c.onSurfaceVariant),
    blockquotePadding: const EdgeInsets.fromLTRB(14, 8, 14, 8),
    blockquoteDecoration: BoxDecoration(
      color: c.surfaceContainer,
      border: Border(left: BorderSide(color: c.primary, width: 3)),
    ),
    code: body.copyWith(
      fontFamily: 'monospace',
      fontSize: 13.5 * scale,
      backgroundColor: c.surfaceContainerHigh,
    ),
    codeblockPadding: const EdgeInsets.all(12),
    codeblockDecoration: BoxDecoration(
      color: c.surfaceContainerHigh,
      borderRadius: BorderRadius.circular(kRadiusS),
    ),
    tableHead: body.copyWith(fontWeight: FontWeight.w600, fontSize: 14 * scale),
    tableBody: body.copyWith(fontSize: 14 * scale, height: 1.4),
    tableHeadAlign: TextAlign.left,
    tableBorder: TableBorder.all(color: c.outlineVariant),
    tableColumnWidth: const IntrinsicColumnWidth(),
    tableCellsPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
    tableCellsDecoration: BoxDecoration(color: c.surfaceContainerLowest),
    horizontalRuleDecoration: BoxDecoration(
      border: Border(top: BorderSide(color: c.outlineVariant)),
    ),
  );
}
