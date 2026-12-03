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
