/** What the user asks an agent to make. The words are for the agent, like those of the bots. */
export const MAKE_KINDS = ['auto', 'site', 'file'] as const;
export type MakeKind = (typeof MAKE_KINDS)[number];

const KIND_WORDS: Record<MakeKind, string> = {
  auto: '内容から選んでください（サイト、またはファイル）',
  site: 'サイト（Web アプリ、ページ）',
  file: 'ファイル（HTML、Markdown、スライド、画像など）',
};

/** The name of the terminal. */
export const titleOf = (request: string) => Array.from(request.trim().split('\n')[0].trim()).slice(0, 24).join('');

/** The name of the folder. */
export const folderNameOf = (request: string, now = new Date()) => {
  const two = (value: number) => String(value).padStart(2, '0');
  return `${now.getFullYear()}${two(now.getMonth() + 1)}${two(now.getDate())}-${titleOf(request)}`;
};

export const promptOf = (kind: MakeKind, request: string, rules: string) => `MD-E の「作る」から頼みます。次のものを作ってください。

種類: ${KIND_WORDS[kind]}

作るもの:
${request.trim()}

決まり:
${rules.trim()}
できあがって確かめ終わったら、MCP サーバー md-e の report_made で知らせてください。道具がないときは、できあがったものの場所を書いてください。`;
