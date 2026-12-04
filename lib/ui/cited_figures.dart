import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../src/rust/api/documents.dart' as docs_api;
import 'citations.dart';
import 'document_viewer.dart';

/// Figura di una pagina citata.
class CitedFigure {
  CitedFigure(this.documentId, this.page, this.bytes);
  final int documentId;
  final int page;
  final Uint8List bytes;
}

/// Figure già caricate: le risposte si ridisegnano spesso.
final _cache = <String, Future<List<CitedFigure>>>{};

Future<List<CitedFigure>> _load(
  String workspace,
  List<Citation> sources,
  int max,
) async {
  final out = <CitedFigure>[];
  final pages = <String>{};
  for (final s in sources) {
    var page = s.page;
    if (page == null && s.section != null) {
      page = (await docs_api.sectionPage(
        workspace: workspace,
        id: s.documentId,
        number: s.section!,
      ))?.toInt();
    }
    if (page == null || !pages.add('${s.documentId}/$page')) continue;
    final figs = await docs_api.pageFigures(
      workspace: workspace,
      id: s.documentId,
      page: page,
    );
    for (final f in figs) {
      out.add(CitedFigure(s.documentId, page, f));
      if (out.length >= max) return out;
    }
  }
  return out;
}

/// Sotto una risposta: le figure (schermate, schemi, foto) delle pagine
/// citate, cliccabili per ingrandirle o aprire il documento a quella pagina.
class CitedFigures extends StatelessWidget {
  const CitedFigures({
    super.key,
    required this.workspace,
    required this.answer,
    this.max = 6,
  });

  final String workspace;
  final String answer;
  final int max;

  @override
  Widget build(BuildContext context) {
    final sources = citedSources(answer);
    if (sources.isEmpty) return const SizedBox.shrink();
    final key =
        '$workspace|${sources.map((s) => '${s.documentId}:${s.page}:${s.section}').join(',')}';
    final future = _cache.putIfAbsent(
      key,
      () => _load(workspace, sources, max).catchError((_) => <CitedFigure>[]),
    );
    return FutureBuilder<List<CitedFigure>>(
      future: future,
      builder: (context, snap) {
        final figs = snap.data ?? const [];
        if (figs.isEmpty) return const SizedBox.shrink();
        return FigureStrip(
          figures: figs,
          onOpenPage: (f) => openDocument(context, f.documentId, page: f.page),
        );
      },
    );
  }
}

/// Miniature delle figure, con titolo e didascalia «D10 p.23».
class FigureStrip extends StatelessWidget {
  const FigureStrip({super.key, required this.figures, this.onOpenPage});

  final List<CitedFigure> figures;
  final void Function(CitedFigure)? onOpenPage;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Icon(Icons.image_outlined, size: 16, color: c.onSurfaceVariant),
              const SizedBox(width: 6),
              Flexible(
                child: Text(
                  'Immagini dalle pagine citate',
                  style: theme.textTheme.labelMedium?.copyWith(
                    color: c.onSurfaceVariant,
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 10,
            runSpacing: 10,
            children: [
              for (final f in figures)
                _Thumb(figure: f, onOpenPage: onOpenPage),
            ],
          ),
        ],
      ),
    );
  }
}

class _Thumb extends StatelessWidget {
  const _Thumb({required this.figure, this.onOpenPage});

  final CitedFigure figure;
  final void Function(CitedFigure)? onOpenPage;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final label = 'D${figure.documentId} p.${figure.page}';
    return Tooltip(
      message: 'Ingrandisci ($label)',
      child: InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: () => _show(context),
        child: Container(
          constraints: const BoxConstraints(maxWidth: 240),
          decoration: BoxDecoration(
            border: Border.all(color: c.outlineVariant),
            borderRadius: BorderRadius.circular(10),
          ),
          clipBehavior: Clip.antiAlias,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Image.memory(
                figure.bytes,
                height: 130,
                fit: BoxFit.cover,
                alignment: Alignment.topCenter,
                gaplessPlayback: true,
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                child: Text(label, style: theme.textTheme.labelSmall),
              ),
            ],
          ),
        ),
      ),
    );
  }

  void _show(BuildContext context) {
    final size = MediaQuery.sizeOf(context);
    showDialog<void>(
      context: context,
      builder: (ctx) => Dialog(
        insetPadding: const EdgeInsets.all(16),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: size.width * 0.9,
            maxHeight: size.height * 0.9,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: InteractiveViewer(
                  maxScale: 5,
                  child: Image.memory(figure.bytes, fit: BoxFit.contain),
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(8),
                child: Wrap(
                  spacing: 8,
                  alignment: WrapAlignment.end,
                  children: [
                    if (onOpenPage != null)
                      TextButton.icon(
                        onPressed: () {
                          Navigator.pop(ctx);
                          onOpenPage!(figure);
                        },
                        icon: const Icon(Icons.menu_book_outlined, size: 18),
                        label: Text(
                          'Apri D${figure.documentId} a pagina ${figure.page}',
                        ),
                      ),
                    TextButton(
                      onPressed: () => Navigator.pop(ctx),
                      child: const Text('Chiudi'),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
