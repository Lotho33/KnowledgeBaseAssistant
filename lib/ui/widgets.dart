import 'package:material_ui/material_ui.dart';

Future<String?> promptText(
  BuildContext context, {
  required String title,
  required String label,
  String initial = '',
  String? message,
}) {
  final controller = TextEditingController(text: initial);
  return showDialog<String>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(title),
      content: SizedBox(
        width: 420,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (message != null) ...[Text(message), const SizedBox(height: 16)],
            TextField(
              controller: controller,
              autofocus: true,
              decoration: InputDecoration(labelText: label),
              onSubmitted: (v) => Navigator.pop(ctx, v),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(ctx),
          child: const Text('Annulla'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(ctx, controller.text),
          child: const Text('OK'),
        ),
      ],
    ),
  );
}

Future<bool> confirm(
  BuildContext context, {
  required String title,
  required String message,
  required String action,
}) async {
  final r = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(title),
      content: SizedBox(width: 420, child: Text(message)),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(ctx, false),
          child: const Text('Annulla'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(ctx, true),
          child: Text(action),
        ),
      ],
    ),
  );
  return r ?? false;
}

void showMessage(BuildContext context, String message, {bool error = false}) {
  final c = Theme.of(context).colorScheme;
  ScaffoldMessenger.of(context).showSnackBar(
    SnackBar(
      content: Text(message),
      backgroundColor: error ? c.error : null,
      duration: Duration(seconds: error ? 8 : 4),
      showCloseIcon: true,
    ),
  );
}

IconData kindIcon(String kind) => switch (kind) {
  'pdf' => Icons.picture_as_pdf_outlined,
  'docx' => Icons.description_outlined,
  'xlsx' || 'xlsm' || 'xls' || 'ods' || 'csv' => Icons.table_chart_outlined,
  _ => Icons.article_outlined,
};

String kindLabel(String kind) => switch (kind) {
  'pdf' => 'PDF',
  'docx' => 'Word',
  'xlsx' || 'xlsm' || 'xls' || 'ods' => 'Foglio di calcolo',
  'csv' => 'CSV',
  'md' || 'markdown' => 'Markdown',
  _ => 'Testo',
};

/// Scelta fra poche opzioni che si adatta alla larghezza: pulsanti
/// segmentati quando c'è spazio, elenco verticale quando la finestra è
/// stretta (i segmenti con etichette lunghe altrimenti escono dallo schermo).
class AdaptiveChoice<T> extends StatelessWidget {
  const AdaptiveChoice({
    super.key,
    required this.options,
    required this.selected,
    required this.onChanged,
    this.minWideWidth = 560,
  });

  /// Valore, etichetta e icona facoltativa di ogni opzione.
  final List<(T, String, IconData?)> options;
  final T selected;
  final ValueChanged<T> onChanged;

  /// Larghezza sotto la quale si passa all'elenco verticale.
  final double minWideWidth;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, box) {
        if (box.maxWidth >= minWideWidth) {
          return SegmentedButton<T>(
            segments: [
              for (final (v, label, icon) in options)
                ButtonSegment(
                  value: v,
                  label: Text(label),
                  icon: icon == null ? null : Icon(icon),
                ),
            ],
            selected: {selected},
            showSelectedIcon: false,
            onSelectionChanged: (s) => onChanged(s.first),
          );
        }
        return RadioGroup<T>(
          groupValue: selected,
          onChanged: (v) {
            if (v != null) onChanged(v);
          },
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (v, label, icon) in options)
                RadioListTile<T>(
                  value: v,
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  title: Text(label),
                  secondary: icon == null ? null : Icon(icon, size: 20),
                ),
            ],
          ),
        );
      },
    );
  }
}

/// Campo e pulsanti affiancati quando c'è spazio, uno sotto l'altro quando
/// la finestra è stretta.
class FieldWithActions extends StatelessWidget {
  const FieldWithActions({
    super.key,
    required this.field,
    required this.actions,
    this.fieldWidth,
    this.minWideWidth = 520,
  });

  final Widget field;
  final List<Widget> actions;

  /// Larghezza fissa del campo quando affiancato (null = tutto lo spazio).
  final double? fieldWidth;
  final double minWideWidth;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, box) {
        if (box.maxWidth >= minWideWidth) {
          return Row(
            children: [
              if (fieldWidth == null)
                Expanded(child: field)
              else
                SizedBox(width: fieldWidth, child: field),
              for (final a in actions) ...[const SizedBox(width: 8), a],
            ],
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            field,
            const SizedBox(height: 8),
            Wrap(spacing: 8, runSpacing: 8, children: actions),
          ],
        );
      },
    );
  }
}

/// «2026-12-04 10:15:00» → «4/12/2026 alle 10:15» (invariato se non è una data).
String formatDateTime(String s) {
  final d = DateTime.tryParse(s);
  if (d == null) return s;
  String two(int n) => n.toString().padLeft(2, '0');
  return '${d.day}/${d.month}/${d.year} alle ${two(d.hour)}:${two(d.minute)}';
}
