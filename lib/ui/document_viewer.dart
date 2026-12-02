import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../theme.dart';
import '../src/rust/api/documents.dart' as doc_api;
import 'widgets.dart';

/// Una pagina del Markdown canonico (delimitata dai marcatori `<!-- p:N -->`).
class DocPage {
  DocPage(this.number, this.text);
  final int? number;
  final String text;
}

final _pageMarker = RegExp(r'<!-- p:(\d+) -->');

List<DocPage> splitPages(String markdown) {
  final matches = _pageMarker.allMatches(markdown).toList();
  if (matches.isEmpty) return [DocPage(null, markdown)];
  final pages = <DocPage>[];
  final before = markdown.substring(0, matches.first.start).trim();
  if (before.isNotEmpty) pages.add(DocPage(null, before));
  for (var i = 0; i < matches.length; i++) {
    final end = i + 1 < matches.length ? matches[i + 1].start : markdown.length;
    pages.add(
      DocPage(
        int.parse(matches[i].group(1)!),
        markdown.substring(matches[i].end, end).trim(),
      ),
    );
  }
  return pages;
}

/// Apre il visualizzatore di un documento, eventualmente a una pagina.
Future<void> openDocument(
  BuildContext context,
  int documentId, {
  int? page,
}) async {
  final state = context.read<AppState>();
  final doc = state.documentById(documentId);
  if (doc == null) {
    showMessage(context, 'Documento D$documentId non trovato', error: true);
    return;
  }
  await showDialog<void>(
    context: context,
    builder: (_) => ChangeNotifierProvider.value(
      value: state,
      child: DocumentViewer(doc: doc, initialPage: page),
    ),
  );
}

class DocumentViewer extends StatefulWidget {
  const DocumentViewer({super.key, required this.doc, this.initialPage});

  final doc_api.DocumentInfo doc;
  final int? initialPage;

  @override
  State<DocumentViewer> createState() => _DocumentViewerState();
}

class _DocumentViewerState extends State<DocumentViewer> {
  String? _markdown;
  List<DocPage> _pages = [];
  int _index = 0;
  bool _editing = false;
  final _editor = TextEditingController();

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final state = context.read<AppState>();
    final md = await doc_api.documentMarkdown(
      workspace: state.workspaceId!,
      id: widget.doc.id,
    );
    final pages = splitPages(md);
    var index = 0;
    if (widget.initialPage != null) {
      final i = pages.indexWhere((p) => p.number == widget.initialPage);
      if (i >= 0) index = i;
    }
    setState(() {
      _markdown = md;
      _pages = pages;
      _index = index;
    });
  }

  Future<void> _openOriginal() async {
    final state = context.read<AppState>();
    final path = await doc_api.documentOriginalPath(
      workspace: state.workspaceId!,
      id: widget.doc.id,
    );
    final ok = await launchUrl(Uri.file(path));
    if (!ok && mounted) {
      showMessage(context, 'Impossibile aprire $path', error: true);
    }
  }

  Future<void> _save() async {
    final state = context.read<AppState>();
    try {
      await doc_api.updateDocumentMarkdown(
        workspace: state.workspaceId!,
        id: widget.doc.id,
        markdown: _editor.text,
      );
      await state.refreshDocuments();
      setState(() => _editing = false);
      await _load();
      if (mounted) showMessage(context, 'Conversione aggiornata');
    } catch (e) {
      if (mounted) showMessage(context, errorText(e), error: true);
    }
  }

  @override
  Widget build(BuildContext context) {
    final size = MediaQuery.of(context).size;
    final page = _pages.isEmpty ? null : _pages[_index];
    return Dialog(
      insetPadding: const EdgeInsets.all(24),
      child: SizedBox(
        width: size.width * 0.85,
        height: size.height * 0.88,
        child: Column(
          children: [
            ListTile(
              leading: Icon(kindIcon(widget.doc.kind)),
              title: Text('D${widget.doc.id} — ${widget.doc.title}'),
              subtitle: Text(
                '${widget.doc.filename} · conversione '
                '${_conversionLabel(widget.doc.conversion)}',
              ),
              trailing: Wrap(
                spacing: 8,
                children: [
                  if (!_editing)
                    OutlinedButton.icon(
                      onPressed: _markdown == null
                          ? null
                          : () => setState(() {
                              _editor.text = _markdown!;
                              _editing = true;
                            }),
                      icon: const Icon(Icons.edit_outlined),
                      label: const Text('Correggi testo'),
                    ),
                  if (_editing) ...[
                    TextButton(
                      onPressed: () => setState(() => _editing = false),
                      child: const Text('Annulla'),
                    ),
                    FilledButton.icon(
                      onPressed: _save,
                      icon: const Icon(Icons.save_outlined),
                      label: const Text('Salva'),
                    ),
                  ],
                  OutlinedButton.icon(
                    onPressed: _openOriginal,
                    icon: const Icon(Icons.open_in_new),
                    label: const Text('Apri originale'),
                  ),
                  IconButton(
                    tooltip: 'Chiudi',
                    onPressed: () => Navigator.pop(context),
                    icon: const Icon(Icons.close),
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            if (_markdown == null)
              const Expanded(child: Center(child: CircularProgressIndicator()))
            else if (_editing)
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: TextField(
                    controller: _editor,
                    maxLines: null,
                    expands: true,
                    style: const TextStyle(fontFamily: 'monospace'),
                    decoration: const InputDecoration(
                      helperText:
                          'Markdown usato dal modello. I marcatori <!-- p:N --> '
                          'indicano le pagine: mantienili per le citazioni.',
                    ),
                  ),
                ),
              )
            else ...[
              if (_pages.length > 1) _pager(),
              Expanded(
                child: Markdown(
                  key: ValueKey(_index),
                  data: page?.text.isEmpty ?? true
                      ? '_(nessun testo estratto in questa pagina: probabile '
                            'immagine. Prova «Converti con AI» dalla lista '
                            'documenti.)_'
                      : page!.text,
                  selectable: true,
                  styleSheet: markdownStyle(Theme.of(context)),
                  padding: const EdgeInsets.all(24),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _pager() {
    final label = _pages[_index].number != null
        ? 'Pagina ${_pages[_index].number} di ${_pages.where((p) => p.number != null).length}'
        : 'Inizio';
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
      child: Row(
        children: [
          IconButton(
            onPressed: _index > 0 ? () => setState(() => _index--) : null,
            icon: const Icon(Icons.chevron_left),
          ),
          Text(label),
          IconButton(
            onPressed: _index < _pages.length - 1
                ? () => setState(() => _index++)
                : null,
            icon: const Icon(Icons.chevron_right),
          ),
        ],
      ),
    );
  }
}

String _conversionLabel(String c) => switch (c) {
  'ai' => 'AI',
  'manual' => 'corretta a mano',
  _ => 'locale',
};
