import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/ui/citations.dart';
import 'package:knowledge_base_assistant/ui/document_viewer.dart';

void main() {
  group('citazioni', () {
    test('singola con pagina', () {
      expect(
        linkCitations('Entro 5 giorni [D3 p.12].'),
        'Entro 5 giorni [D3 p.12](kba://doc/3?p=12).',
      );
    });

    test('paragrafo senza pagina', () {
      expect(
        linkCitations('Vedi [D3 §19.1.2]'),
        'Vedi [D3 §19.1.2](kba://doc/3)',
      );
    });

    test('più fonti nello stesso gruppo', () {
      expect(
        linkCitations('[D3 p.2; D5 p.7]'),
        '[D3 p.2](kba://doc/3?p=2) [D5 p.7](kba://doc/5?p=7)',
      );
    });

    test('link già presenti non vengono toccati', () {
      const s = '[D3 p.2](kba://doc/3?p=2)';
      expect(linkCitations(s), s);
    });

    test('parsing del link', () {
      final c = parseCitationLink('kba://doc/7?p=4')!;
      expect(c.documentId, 7);
      expect(c.page, 4);
      expect(parseCitationLink('https://example.com'), isNull);
    });
  });

  test('suddivisione in pagine', () {
    final pages = splitPages('<!-- p:1 -->\nUno\n<!-- p:2 -->\nDue');
    expect(pages.length, 2);
    expect(pages[1].number, 2);
    expect(pages[1].text, 'Due');
  });
}
