/// Citazioni nelle risposte: `[D3 p.12]`, `[D3 §19.1.2]`, `[D3 p.12; D5 p.2]`.
///
/// Vengono trasformate in link Markdown `kba://doc/<id>?p=<pagina>&s=<paragrafo>`
/// così che un clic apra il documento alla pagina o al paragrafo citato.
library;

class Citation {
  Citation(this.documentId, this.page, [this.section]);
  final int documentId;
  final int? page;

  /// Numero di paragrafo (es. "4.2.1"), se citato.
  final String? section;
}

final _group = RegExp(r'\[(D\d+[^\[\]]*)\](?!\()');
final _part = RegExp(r'D(\d+)([^;]*)');
final _pageRe = RegExp(r'p(?:ag)?\.?\s*(\d+)');
final _sectionRe = RegExp(r'§\s*(\d+(?:\.\d+)*)');

String linkCitations(String markdown) {
  return markdown.replaceAllMapped(_group, (g) {
    final inner = g.group(1)!;
    final parts = <String>[];
    for (final m in _part.allMatches(inner)) {
      final label = m.group(0)!.trim().replaceAll(RegExp(r',$'), '');
      final page = _pageRe.firstMatch(m.group(2) ?? '')?.group(1);
      final section = _sectionRe.firstMatch(m.group(2) ?? '')?.group(1);
      final query = [
        if (page != null) 'p=$page',
        if (section != null) 's=$section',
      ].join('&');
      final href = 'kba://doc/${m.group(1)}${query.isEmpty ? '' : '?$query'}';
      parts.add('[$label]($href)');
    }
    return parts.isEmpty ? g.group(0)! : parts.join(' ');
  });
}

Citation? parseCitationLink(String? href) {
  if (href == null || !href.startsWith('kba://doc/')) return null;
  final uri = Uri.parse(href);
  final id = int.tryParse(
    uri.pathSegments.isNotEmpty ? uri.pathSegments.last : uri.host,
  );
  if (id == null) return null;
  return Citation(
    id,
    int.tryParse(uri.queryParameters['p'] ?? ''),
    uri.queryParameters['s'],
  );
}

/// Fonti citate in una risposta, senza ripetizioni e nell'ordine in cui
/// compaiono (al massimo [max]): servono a mostrare le figure delle pagine.
List<Citation> citedSources(String markdown, {int max = 6}) {
  final out = <Citation>[];
  final seen = <String>{};
  for (final g in _group.allMatches(markdown)) {
    for (final m in _part.allMatches(g.group(1)!)) {
      final id = int.parse(m.group(1)!);
      final page = int.tryParse(
        _pageRe.firstMatch(m.group(2) ?? '')?.group(1) ?? '',
      );
      final section = _sectionRe.firstMatch(m.group(2) ?? '')?.group(1);
      if (page == null && section == null) continue;
      final key = page != null ? '$id p$page' : '$id §$section';
      if (seen.add(key)) out.add(Citation(id, page, section));
      if (out.length >= max) return out;
    }
  }
  return out;
}
