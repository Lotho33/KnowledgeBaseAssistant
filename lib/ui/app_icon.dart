import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

/// Icona dell'app: documenti con un fumetto di risposta. Disegnata a codice,
/// così è identica nel logo in alto e nei file d'icona generati
/// (`tool/render_icon_test.dart`).
class AppIcon extends StatelessWidget {
  const AppIcon({super.key, this.size = 44, this.shadow = true});

  final double size;
  final bool shadow;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(size * 0.22),
        boxShadow: shadow
            ? [
                BoxShadow(
                  color: AppIconPainter.start.withValues(alpha: 0.35),
                  blurRadius: 12,
                  offset: const Offset(0, 4),
                ),
              ]
            : null,
      ),
      child: CustomPaint(size: Size.square(size), painter: AppIconPainter()),
    );
  }
}

class AppIconPainter extends CustomPainter {
  static const start = Color(0xFF4F5BEA);
  static const end = Color(0xFF9A4FE0);
  static const accent = Color(0xFFFFC24B);

  /// Margine trasparente (per le icone di sistema che non vanno a filo).
  final double inset;

  AppIconPainter({this.inset = 0});

  @override
  void paint(Canvas canvas, Size size) {
    final s = size.width - 2 * inset;
    canvas.save();
    canvas.translate(inset, inset);
    Rect r(double x, double y, double w, double h) =>
        Rect.fromLTWH(x * s, y * s, w * s, h * s);
    RRect rr(Rect rect, double radius) =>
        RRect.fromRectAndRadius(rect, Radius.circular(radius * s));

    // Fondo.
    final bg = r(0, 0, 1, 1);
    canvas.drawRRect(
      rr(bg, 0.22),
      Paint()
        ..shader = const LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [start, end],
        ).createShader(bg),
    );

    // Foglio dietro, ruotato.
    canvas.save();
    canvas.translate(0.42 * s, 0.46 * s);
    canvas.rotate(-10 * math.pi / 180);
    canvas.translate(-0.42 * s, -0.46 * s);
    canvas.drawRRect(
      rr(r(0.2, 0.2, 0.44, 0.54), 0.06),
      Paint()..color = Colors.white.withValues(alpha: 0.38),
    );
    canvas.restore();

    // Foglio davanti con le righe di testo.
    canvas.drawRRect(
      rr(r(0.27, 0.19, 0.44, 0.56), 0.06),
      Paint()..color = Colors.white,
    );
    final line = Paint()..color = start.withValues(alpha: 0.45);
    for (final (y, w) in [(0.29, 0.3), (0.38, 0.3), (0.47, 0.2)]) {
      canvas.drawRRect(rr(r(0.34, y, w, 0.045), 0.0225), line);
    }

    // Fumetto della risposta.
    final bubble = Path()
      ..addRRect(rr(r(0.46, 0.52, 0.38, 0.27), 0.1))
      ..moveTo(0.54 * s, 0.77 * s)
      ..lineTo(0.52 * s, 0.86 * s)
      ..lineTo(0.63 * s, 0.78 * s)
      ..close();
    canvas.drawShadow(bubble, Colors.black, 0.012 * s, false);
    canvas.drawPath(bubble, Paint()..color = accent);
    final dot = Paint()..color = const Color(0xFF3A2A00);
    for (final x in [0.565, 0.65, 0.735]) {
      canvas.drawCircle(Offset(x * s, 0.655 * s), 0.03 * s, dot);
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(AppIconPainter old) => old.inset != inset;
}
