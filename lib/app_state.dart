import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:material_ui/material_ui.dart';

import 'src/rust/api/app.dart' as app_api;
import 'src/rust/api/chat.dart' as chat_api;
import 'src/rust/api/compile.dart' as compile_api;
import 'src/rust/api/documents.dart' as doc_api;
import 'src/rust/api/settings.dart' as settings_api;
import 'src/rust/api/update.dart' as update_api;

/// Stato condiviso dell'app: workspace corrente, documenti, impostazioni.
class AppState extends ChangeNotifier {
  AppState({required this.dataDir});

  final String dataDir;

  List<app_api.WorkspaceInfo> workspaces = [];
  String? workspaceId;
  List<doc_api.DocumentInfo> documents = [];
  chat_api.ContextEstimate? context;
  settings_api.AppSettings? settings;

  /// Versione più recente disponibile (null = aggiornata o non controllato).
  update_api.UpdateInfo? update;

  /// Import in corso: nome del file e posizione nella coda.
  String? importing;

  /// Stato della compilazione in background (aggiornato ogni 2 secondi).
  compile_api.CompileStatus? compile;
  Timer? _poll;
  int _ticks = 0;
  String _compileKey = '';

  /// Interroga lo stato della compilazione e, ogni tanto, allinea la
  /// knowledge base alla cartella dei documenti originali.
  void _startPolling() {
    _poll ??= Timer.periodic(const Duration(seconds: 2), (_) => _tick());
  }

  Future<void> _tick() async {
    _ticks++;
    try {
      final c = await compile_api.compileStatus();
      final key =
          '${c.active}|${c.paused}|${c.waitingUntil}|${c.documentId}|'
          '${c.done}|${c.total}|${c.message}';
      if (key != _compileKey) {
        _compileKey = key;
        compile = c;
        // Avanzamento o documento completato: aggiorna l'elenco.
        await refreshDocuments();
      }
      if (_ticks % 10 == 0) await syncOriginals();
    } catch (_) {
      // Stato non disponibile per un attimo: si riprova al giro successivo.
    }
  }

  /// Allinea la knowledge base alla cartella «Documenti originali».
  Future<doc_api.SyncReport?> syncOriginals() async {
    final ws = workspaceId;
    if (ws == null) return null;
    final r = await doc_api.syncOriginals(workspace: ws);
    if (r.added.isNotEmpty || r.updated.isNotEmpty || r.removed.isNotEmpty) {
      await refreshDocuments();
    }
    return r;
  }

  @override
  void dispose() {
    _poll?.cancel();
    super.dispose();
  }

  /// Tema chiaro/scuro/di sistema (preferenza salvata in ui.json).
  ThemeMode themeMode = ThemeMode.dark;

  File get _uiFile => File('$dataDir${Platform.pathSeparator}ui.json');

  void _loadUiPrefs() {
    try {
      final j = jsonDecode(_uiFile.readAsStringSync()) as Map<String, dynamic>;
      themeMode = ThemeMode.values.firstWhere(
        (m) => m.name == j['theme'],
        orElse: () => ThemeMode.dark,
      );
      firstRunDone = j['first_run_done'] == true;
    } catch (_) {
      // Primo avvio o file illeggibile: restano i valori predefiniti.
    }
  }

  Future<void> _saveUiPrefs() => _uiFile.writeAsString(
    jsonEncode({'theme': themeMode.name, 'first_run_done': firstRunDone}),
  );

  Future<void> setThemeMode(ThemeMode mode) async {
    themeMode = mode;
    notifyListeners();
    await _saveUiPrefs();
  }

  /// Il primo avvio guidato è stato completato o rimandato.
  bool firstRunDone = false;

  Future<void> setFirstRunDone() async {
    firstRunDone = true;
    await _saveUiPrefs();
  }

  /// Domanda da fare appena la chat è pronta (dal primo avvio guidato).
  String? _pendingQuestion;

  void askWhenReady(String question) {
    _pendingQuestion = question;
    notifyListeners();
  }

  String? takePendingQuestion() {
    final q = _pendingQuestion;
    _pendingQuestion = null;
    return q;
  }

  /// Almeno un provider LLM configurato (Gemini o OpenRouter).
  bool get hasProvider =>
      (settings?.hasApiKey ?? false) || (settings?.hasOpenrouterKey ?? false);

  app_api.WorkspaceInfo? get workspace {
    for (final w in workspaces) {
      if (w.id == workspaceId) return w;
    }
    return null;
  }

  Future<void> load() async {
    _loadUiPrefs();
    workspaces = await app_api.listWorkspaces();
    if (workspaces.isNotEmpty && !workspaces.any((w) => w.id == workspaceId)) {
      workspaceId = workspaces.first.id;
    }
    await Future.wait([refreshDocuments(), refreshSettings()]);
    await syncOriginals();
    _startPolling();
    // In background: senza rete o senza versioni pubblicate non succede nulla.
    unawaited(checkForUpdate().catchError((_) => null));
  }

  /// Controlla se c'è una versione più recente; la restituisce.
  Future<update_api.UpdateInfo?> checkForUpdate() async {
    update = await update_api.checkForUpdate();
    notifyListeners();
    return update;
  }

  Future<void> refreshSettings() async {
    settings = await settings_api.getSettings();
    // Il budget effettivo dipende da provider e modello scelti.
    final ws = workspaceId;
    if (ws != null) context = await chat_api.contextEstimate(workspace: ws);
    notifyListeners();
  }

  Future<void> refreshDocuments() async {
    final ws = workspaceId;
    if (ws == null) return;
    documents = await doc_api.listDocuments(workspace: ws);
    context = await chat_api.contextEstimate(workspace: ws);
    workspaces = await app_api.listWorkspaces();
    notifyListeners();
  }

  Future<void> selectWorkspace(String id) async {
    workspaceId = id;
    documents = [];
    notifyListeners();
    await refreshDocuments();
    await syncOriginals();
  }

  Future<void> createWorkspace(String name) async {
    final id = await app_api.createWorkspace(name: name);
    workspaces = await app_api.listWorkspaces();
    await selectWorkspace(id);
  }

  /// Importa un file `.kba` come nuova knowledge base e la apre.
  Future<void> importWorkspace(
    String path,
    String name, {
    bool applySettings = false,
    bool replaceEmpty = false,
  }) async {
    final empty = [
      for (final w in workspaces)
        if (w.documentCount == 0) w.id,
    ];
    final id = await app_api.importWorkspace(
      path: path,
      name: name,
      applySettings: applySettings,
    );
    if (replaceEmpty) {
      for (final e in empty) {
        await app_api.deleteWorkspace(id: e);
      }
    }
    workspaces = await app_api.listWorkspaces();
    if (applySettings) settings = await settings_api.getSettings();
    await selectWorkspace(id);
  }

  Future<void> renameWorkspace(String name) async {
    await app_api.renameWorkspace(id: workspaceId!, name: name);
    workspaces = await app_api.listWorkspaces();
    notifyListeners();
  }

  Future<void> deleteWorkspace() async {
    await app_api.deleteWorkspace(id: workspaceId!);
    workspaceId = null;
    await load();
  }

  /// Importa i file uno alla volta; restituisce gli errori per file.
  Future<List<String>> importFiles(List<String> paths) async {
    final errors = <String>[];
    for (var i = 0; i < paths.length; i++) {
      final name = paths[i].split(RegExp(r'[\\/]')).last;
      importing = paths.length > 1
          ? '$name (${i + 1} di ${paths.length})'
          : name;
      notifyListeners();
      try {
        await doc_api.importDocument(workspace: workspaceId!, path: paths[i]);
      } catch (e) {
        errors.add('$name: ${errorText(e)}');
      }
      await refreshDocuments();
    }
    importing = null;
    notifyListeners();
    return errors;
  }

  doc_api.DocumentInfo? documentById(int id) {
    for (final d in documents) {
      if (d.id == id) return d;
    }
    return null;
  }
}

/// Testo leggibile di un errore proveniente da Rust.
String errorText(Object e) {
  final s = e.toString();
  final m = RegExp(r'^AnyhowException\((.*)\)$', dotAll: true).firstMatch(s);
  // Rust aggiunge talvolta un backtrace dopo il messaggio: lo omettiamo.
  return (m?.group(1) ?? s).split('\n\nStack backtrace:').first.trim();
}

String formatTokens(int t) {
  if (t >= 1000000) return '${(t / 1000000).toStringAsFixed(1)}M';
  if (t >= 1000) return '${(t / 1000).round()}k';
  return '$t';
}
