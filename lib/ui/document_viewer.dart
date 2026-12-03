import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../theme.dart';
import '../src/rust/api/documents.dart' as doc_api;
import 'citations.dart';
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

/// Apre il visualizzatore di un documento, eventualmente a una pagina o a un
/// paragrafo numerato.
Future<void> openDocument(
  BuildContext context,
  int documentId, {
  int? page,
  String? section,
}) async {
  final state = context.read<AppState>();
  final doc = state.documentById(documentId);
  if (doc == null) {
    showMessage(context, 'Documento D$documentId non trovato', error: true);
    return;
  }
  if (page == null && section != null) {
    page = (await doc_api.sectionPage(
      workspace: state.workspaceId!,
      id: documentId,
      number: section,
    ))?.toInt();
  }
  if (!context.mounted) return;
  await showDialog<void>(
    context: context,
    builder: (_) => ChangeNotifierProvider.value(
      value: state,
      child: DocumentViewer(doc: doc, initialPage: page, section: section),
    ),
  );
}

class DocumentViewer extends StatefulWidget {
  const DocumentViewer({
    super.key,
    required this.doc,
    this.initialPage,
    this.section,
  });

  final doc_api.DocumentInfo doc;
  final int? initialPage;

  /// Paragrafo citato (es. "4.2.1"), mostrato accanto al numero di pagina.
  final String? section;

  @override
  State<DocumentViewer> createState() => _DocumentViewerState();
}

class _DocumentViewerState extends State<DocumentViewer> {
  /// Markdown originale (per la correzione a mano).
  String? _markdown;
  List<DocPage> _pages = [];
  int _index = 0;
  String? _section;
  List<doc_api.RelatedDocument> _related = [];
  bool _editing = false;
  final _editor = TextEditingController();

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final state = context.read<AppState>();
    final ws = state.workspaceId!;
    final md = await doc_api.documentMarkdown(workspace: ws, id: widget.doc.id);
    // Versione con i rimandi cliccabili; se non riesce, il testo semplice.
    var linked = md;
    try {
      linked = await doc_api.documentMarkdownLinked(
        workspace: ws,
        id: widget.doc.id,
      );
      _related = await doc_api.relatedDocuments(
        workspace: ws,
        id: widget.doc.id,
      );
    } catch (_) {}
    final pages = splitPages(linked);
    var index = 0;
    if (widget.initialPage != null) {
      final i = pages.indexWhere((p) => p.number == widget.initialPage);
      if (i >= 0) index = i;
    }
    if (!mounted) return;
    setState(() {
      _markdown = md;
      _pages = pages;
      _index = index;
      _section ??= widget.section;
    });
  }

  /// Clic su un link nel testo: rimando nello stesso documento → va alla
  /// pagina; in un altro documento → lo apre; link web → browser.
  Future<void> _onLink(String? href) async {
    if (href == null) return;
    final ct = parseCitationLink(href);
    if (ct == null) {
      final uri = Uri.tryParse(href);
      if (uri != null && (uri.scheme == 'http' || uri.scheme == 'https')) {
        await launchUrl(uri);
      }
      return;
    }
    if (ct.documentId == widget.doc.id) {
      final i = _pages.indexWhere((p) => p.number == ct.page);
      setState(() {
        if (i >= 0) _index = i;
        _section = ct.section;
      });
      return;
    }
    await openDocument(
      context,
      ct.documentId,
      page: ct.page,
      section: ct.section,
    );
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
            if (_related.isNotEmpty && !_editing) _relatedBar(),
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
                  onTapLink: (text, href, title) => _onLink(href),
                  padding: const EdgeInsets.all(24),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  /// «Vedi anche»: documenti collegati, con il verso del collegamento.
  Widget _relatedBar() {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 10),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 6, right: 10),
            child: Text(
              'Vedi anche',
              style: theme.textTheme.labelMedium?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          Expanded(
            child: Wrap(
              spacing: 6,
              runSpacing: 6,
              children: [
                for (final r in _related)
                  Tooltip(
                    message: [
                      if (r.outgoing)
                        'Questo documento lo richiama o lo nomina',
                      if (r.incoming) 'Lo richiama o lo nomina D${r.id}',
                    ].join('\n'),
                    child: ActionChip(
                      visualDensity: VisualDensity.compact,
                      avatar: Icon(
                        r.outgoing && r.incoming
                            ? Icons.sync_alt
                            : r.outgoing
                            ? Icons.arrow_forward
                            : Icons.arrow_back,
                        size: 14,
                      ),
                      label: Text(
                        'D${r.id} — ${r.title}',
                        overflow: TextOverflow.ellipsis,
                      ),
                      onPressed: () => openDocument(context, r.id.toInt()),
                    ),
                  ),
              ],
            ),
          ),
        ],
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
            onPressed: _index > 0
                ? () => setState(() {
                    _index--;
                    _section = null;
                  })
                : null,
            icon: const Icon(Icons.chevron_left),
          ),
          Text(label),
          IconButton(
            onPressed: _index < _pages.length - 1
                ? () => setState(() {
                    _index++;
                    _section = null;
                  })
                : null,
            icon: const Icon(Icons.chevron_right),
          ),
          if (_section != null) ...[
            const SizedBox(width: 8),
            Chip(
              visualDensity: VisualDensity.compact,
              avatar: const Icon(Icons.bookmark_outline, size: 16),
              label: Text('Paragrafo $_section'),
            ),
          ],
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
