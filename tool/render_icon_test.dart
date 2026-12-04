// Genera i file d'icona dall'AppIconPainter:
//   flutter test tool/render_icon_test.dart
// Scrive assets/app_icon.png (512), windows/runner/resources/app_icon.ico
// (16–256, PNG incorporati) e build/icon_preview.png.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/ui/app_icon.dart';

Future<Uint8List> render(int px, {double inset = 0}) async {
  final rec = ui.PictureRecorder();
  final canvas = ui.Canvas(rec);
  AppIconPainter(inset: inset * px)
      .paint(canvas, ui.Size(px.toDouble(), px.toDouble()));
  final img = await rec.endRecording().toImage(px, px);
  final data = await img.toByteData(format: ui.ImageByteFormat.png);
  return data!.buffer.asUint8List();
}

Uint8List ico(List<(int, Uint8List)> images) {
  final b = BytesBuilder();
  void u16(int v) => b.add([v & 0xff, v >> 8]);
  void u32(int v) => b.add([v & 0xff, v >> 8 & 0xff, v >> 16 & 0xff, v >> 24]);
  u16(0);
  u16(1);
  u16(images.length);
  var offset = 6 + 16 * images.length;
  for (final (px, png) in images) {
    b.add([px >= 256 ? 0 : px, px >= 256 ? 0 : px, 0, 0]);
    u16(1);
    u16(32);
    u32(png.length);
    u32(offset);
    offset += png.length;
  }
  for (final (_, png) in images) {
    b.add(png);
  }
  return b.toBytes();
}

void main() {
  testWidgets('genera le icone', (t) async {
    await t.runAsync(() async {
      // Piccolo margine: le icone di sistema non vanno a filo del riquadro.
      const inset = 0.04;
      File('assets/app_icon.png')
          .writeAsBytesSync(await render(512, inset: inset));
      Directory('linux/flatpak/icons').createSync(recursive: true);
      for (final px in [128, 256]) {
        File('linux/flatpak/icons/$px.png').writeAsBytesSync(
          await render(px, inset: inset),
        );
      }
      final sizes = [16, 24, 32, 48, 64, 128, 256];
      File('windows/runner/resources/app_icon.ico').writeAsBytesSync(
        ico([for (final px in sizes) (px, await render(px, inset: inset))]),
      );
      Directory('build').createSync(recursive: true);
      File('build/icon_preview.png').writeAsBytesSync(await render(256));
      File('build/icon_preview32.png').writeAsBytesSync(await render(32));
    });
  });
}
