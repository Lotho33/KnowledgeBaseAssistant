import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../app_state.dart';
import '../src/rust/api/chat.dart' as chat_api;
import 'citations.dart';
import 'document_viewer.dart';
import 'widgets.dart';

class ChatPage extends StatefulWidget {
  const ChatPage({super.key});

  @override
  State<ChatPage> createState() => _ChatPageState();
}

class _Msg {
  _Msg(
    this.role,
    this.content, {
    this.meta = '',
    this.id = 0,
    this.fromMemory = false,
    this.feedback = 0,
  });
  final String role;
  String content;
  String meta;
  int id;
  bool fromMemory;

  /// 1 = 👍, -1 = 👎, 0 = nessun giudizio.
  int feedback;
}

class _ChatPageState extends State<ChatPage> {
  List<chat_api.ChatInfo> _chats = [];
  int? _chatId;
  final List<_Msg> _messages = [];
  final _input = TextEditingController();
  final _scroll = ScrollController();
  final _inputFocus = FocusNode();
  StreamSubscription<chat_api.AnswerEvent>? _sub;
  String? _status;

  String get _ws => context.read<AppState>().workspaceId!;

  @override
  void initState() {
    super.initState();
    _loadChats();
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }

  Future<void> _loadChats() async {
    final chats = await chat_api.listChats(workspace: _ws);
    setState(() => _chats = chats);
    if (_chatId == null && chats.isNotEmpty) await _open(chats.first.id);
  }

  Future<void> _open(int id) async {
    final msgs = await chat_api.chatMessages(workspace: _ws, chatId: id);
    setState(() {
      _chatId = id;
      _messages
        ..clear()
        ..addAll(
          msgs.map(
            (m) => _Msg(
              m.role,
              m.content,
              meta: m.meta,
              id: m.id,
              fromMemory: m.fromMemory,
              feedback: m.feedback,
            ),
          ),
        );
    });
    _scrollToEnd();
  }

  Future<void> _newChat() async {
    if (_busy) return;
    setState(() {
      _chatId = null;
      _messages.clear();
    });
    _inputFocus.requestFocus();
  }

  bool get _busy => _sub != null;

  Future<void> _send([String? text]) async {
    final q = (text ?? _input.text).trim();
    if (q.isEmpty || _busy) return;
    final ws = _ws;
    var chatId = _chatId;
    chatId ??= await chat_api.createChat(workspace: ws);
    _input.clear();
    final answer = _Msg('assistant', '');
    setState(() {
      _chatId = chatId;
      _messages
        ..add(_Msg('user', q))
        ..add(answer);
      _status = 'Invio…';
    });
    _scrollToEnd();

    _listen(
      ws,
      chat_api.ask(workspace: ws, chatId: chatId, question: q),
      answer,
    );
  }

  /// Chiede di nuovo la risposta al modello, ignorando la memoria.
  Future<void> _regenerate(_Msg m) async {
    if (_busy || _chatId == null || m.id == 0) return;
    final ws = _ws;
    final i = _messages.indexOf(m);
    final answer = _Msg('assistant', '');
    setState(() {
      // Restano la domanda e i messaggi precedenti; la risposta è sostituita.
      _messages.removeRange(i, _messages.length);
      _messages.add(answer);
      _status = 'Invio…';
    });
    _scrollToEnd();
    _listen(
      ws,
      chat_api.regenerate(workspace: ws, chatId: _chatId!, messageId: m.id),
      answer,
    );
  }

  Future<void> _feedback(_Msg m, int value) async {
    if (m.id == 0) return;
    final v = m.feedback == value ? 0 : value;
    await chat_api.setFeedback(workspace: _ws, messageId: m.id, value: v);
    setState(() => m.feedback = v);
    if (!mounted) return;
    if (v == 1) {
      showMessage(
        context,
        'Risposta approvata: verrà riusata per domande uguali o simili.',
      );
    } else if (v == -1) {
      showMessage(
        context,
        'Risposta tolta dalla memoria: la prossima volta verrà chiesta di nuovo al modello.',
      );
    }
  }

  void _listen(String ws, Stream<chat_api.AnswerEvent> stream, _Msg answer) {
    _sub = stream.listen(
      (e) {
        setState(() {
          switch (e.kind) {
            case 'status':
              _status = e.text;
            case 'delta':
              _status = null;
              answer.content += e.text;
            case 'done':
              answer.meta = e.text;
              answer.id = e.messageId;
              answer.fromMemory = e.fromMemory;
            case 'error':
              answer.content +=
                  '${answer.content.isEmpty ? '' : '\n\n'}⚠️ ${e.text}';
              answer.meta = 'errore';
          }
        });
        _scrollToEnd();
      },
      onDone: () async {
        setState(() {
          _sub = null;
          _status = null;
        });
        final chats = await chat_api.listChats(workspace: ws);
        if (mounted) setState(() => _chats = chats);
      },
      onError: (Object e) {
        setState(() {
          answer.content = '⚠️ ${errorText(e)}';
          _sub = null;
          _status = null;
        });
      },
    );
  }

  void _scrollToEnd() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_scroll.hasClients) {
        _scroll.animateTo(
          _scroll.position.maxScrollExtent,
          duration: const Duration(milliseconds: 200),
          curve: Curves.easeOut,
        );
      }
    });
  }

  Future<void> _deleteChat(chat_api.ChatInfo c) async {
    final ok = await confirm(
      context,
      title: 'Eliminare la conversazione?',
      message: c.title,
      action: 'Elimina',
    );
    if (!ok) return;
    await chat_api.deleteChat(workspace: _ws, chatId: c.id);
    if (_chatId == c.id) {
      _chatId = null;
      _messages.clear();
    }
    await _loadChats();
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    return Row(
      children: [
        SizedBox(width: 260, child: _chatList()),
        const VerticalDivider(width: 1),
        Expanded(
          child: Column(
            children: [
              Expanded(
                child: _messages.isEmpty
                    ? _welcome(state)
                    : ListView.builder(
                        controller: _scroll,
                        padding: const EdgeInsets.fromLTRB(24, 16, 24, 16),
                        itemCount: _messages.length,
                        itemBuilder: (_, i) => _bubble(_messages[i]),
                      ),
              ),
              if (_status != null)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 24),
                  child: Row(
                    children: [
                      const SizedBox(
                        width: 14,
                        height: 14,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          _status!,
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      ),
                    ],
                  ),
                ),
              _composer(state),
            ],
          ),
        ),
      ],
    );
  }

  Widget _chatList() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: const EdgeInsets.all(12),
        child: FilledButton.tonalIcon(
          onPressed: _busy ? null : _newChat,
          icon: const Icon(Icons.add_comment_outlined),
          label: const Text('Nuova conversazione'),
        ),
      ),
      Expanded(
        child: ListView(
          children: [
            for (final c in _chats)
              ListTile(
                dense: true,
                selected: c.id == _chatId,
                title: Text(
                  c.title,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                subtitle: Text(c.createdAt),
                onTap: _busy ? null : () => _open(c.id),
                trailing: IconButton(
                  tooltip: 'Elimina',
                  icon: const Icon(Icons.delete_outline, size: 18),
                  onPressed: _busy ? null : () => _deleteChat(c),
                ),
              ),
          ],
        ),
      ),
    ],
  );

  Widget _welcome(AppState state) {
    final theme = Theme.of(context);
    final ready = state.hasProvider && state.documents.isNotEmpty;
    const examples = [
      'Di cosa parlano i documenti caricati?',
      'Quali documenti riguardano la gestione dei resi e cosa dicono?',
      'Come si esegue la procedura di …? Elencami i passi.',
      'Quali scadenze devo rispettare per …?',
    ];
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 640),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              Icons.forum_outlined,
              size: 56,
              color: theme.colorScheme.primary,
            ),
            const SizedBox(height: 12),
            Text(
              'Chiedi qualcosa sui documenti di «${state.workspace?.name ?? ''}»',
              style: theme.textTheme.titleLarge,
              textAlign: TextAlign.center,
            ),
            const SizedBox(height: 8),
            Text(
              ready
                  ? 'Le risposte citano le fonti: clicca su [D3 p.12] per aprire '
                        'il documento alla pagina giusta.'
                  : !state.hasProvider
                  ? 'Prima configura la chiave API nelle Impostazioni.'
                  : 'Prima aggiungi dei documenti nella sezione Documenti.',
              textAlign: TextAlign.center,
            ),
            const SizedBox(height: 20),
            if (ready)
              Wrap(
                spacing: 8,
                runSpacing: 8,
                alignment: WrapAlignment.center,
                children: [
                  for (final e in examples)
                    ActionChip(
                      label: Text(e),
                      onPressed: () {
                        if (e.contains('…')) {
                          _input.text = e;
                          _inputFocus.requestFocus();
                        } else {
                          _send(e);
                        }
                      },
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }

  Widget _bubble(_Msg m) {
    final theme = Theme.of(context);
    final isUser = m.role == 'user';
    final body = isUser
        ? SelectableText(m.content)
        : MarkdownBody(
            data: m.content.isEmpty ? '…' : linkCitations(m.content),
            selectable: true,
            onTapLink: (text, href, title) {
              final c = parseCitationLink(href);
              if (c != null) openDocument(context, c.documentId, page: c.page);
            },
          );
    return Align(
      alignment: isUser ? Alignment.centerRight : Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 860),
        child: Container(
          margin: const EdgeInsets.symmetric(vertical: 6),
          padding: const EdgeInsets.all(14),
          decoration: BoxDecoration(
            color: isUser
                ? theme.colorScheme.primaryContainer
                : theme.colorScheme.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(14),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              body,
              if (!isUser && m.meta.isNotEmpty) ...[
                const SizedBox(height: 8),
                if (m.fromMemory)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Chip(
                      avatar: const Icon(Icons.history, size: 16),
                      label: const Text('Dalla memoria delle risposte'),
                      visualDensity: VisualDensity.compact,
                      backgroundColor: theme.colorScheme.tertiaryContainer,
                    ),
                  ),
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        m.meta,
                        style: theme.textTheme.labelSmall?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ),
                    if (m.id != 0) ...[
                      IconButton(
                        tooltip: 'Risposta corretta (salvala in memoria)',
                        isSelected: m.feedback == 1,
                        icon: const Icon(Icons.thumb_up_outlined, size: 16),
                        selectedIcon: const Icon(Icons.thumb_up, size: 16),
                        onPressed: _busy ? null : () => _feedback(m, 1),
                      ),
                      IconButton(
                        tooltip: 'Risposta sbagliata (non riusarla)',
                        isSelected: m.feedback == -1,
                        icon: const Icon(Icons.thumb_down_outlined, size: 16),
                        selectedIcon: const Icon(Icons.thumb_down, size: 16),
                        onPressed: _busy ? null : () => _feedback(m, -1),
                      ),
                      IconButton(
                        tooltip: 'Rigenera (chiedi di nuovo al modello)',
                        icon: const Icon(Icons.refresh, size: 16),
                        onPressed: _busy ? null : () => _regenerate(m),
                      ),
                    ],
                    IconButton(
                      tooltip: 'Copia risposta',
                      icon: const Icon(Icons.copy, size: 16),
                      onPressed: () {
                        Clipboard.setData(ClipboardData(text: m.content));
                        showMessage(context, 'Risposta copiata');
                      },
                    ),
                  ],
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _composer(AppState state) {
    final enabled = state.hasProvider && !_busy;
    return Padding(
      padding: const EdgeInsets.fromLTRB(24, 8, 24, 16),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Expanded(
            child: CallbackShortcuts(
              bindings: {
                const SingleActivator(LogicalKeyboardKey.enter): _send,
              },
              child: TextField(
                controller: _input,
                focusNode: _inputFocus,
                enabled: enabled,
                minLines: 1,
                maxLines: 6,
                decoration: const InputDecoration(
                  hintText:
                      'Scrivi una domanda… (Invio per inviare, '
                      'Maiusc+Invio per andare a capo)',
                  border: OutlineInputBorder(),
                ),
              ),
            ),
          ),
          const SizedBox(width: 12),
          FilledButton(
            onPressed: enabled ? _send : null,
            style: FilledButton.styleFrom(
              padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 18),
            ),
            child: const Icon(Icons.send),
          ),
        ],
      ),
    );
  }
}
