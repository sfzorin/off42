import type { Command } from './assistant-context';

export type AssistantImage = {
  base64: string;
  mime: 'image/jpeg' | 'image/png';
  credit: string;
  source: string;
};

// Only the Worker supplies picture bytes and attribution. Keep them out of tool results and the conversation.
export async function assistantImageCommand(args: Record<string, unknown>, asset: AssistantImage): Promise<Command> {
  if (!asset || !['image/jpeg', 'image/png'].includes(asset.mime) || typeof asset.base64 !== 'string' ||
      !asset.base64.length || asset.base64.length > 4 * 1024 * 1024 || typeof asset.credit !== 'string' ||
      !asset.credit.trim() || typeof asset.source !== 'string' || !asset.source.startsWith('https://')) {
    throw new Error('Image data or attribution is missing or exceeds the supported size.');
  }
  return {
    command: 'insert_image', after_id: args.after_id,
    picture: { alt: args.alt, mime: asset.mime, data: asset.base64, credit: asset.credit, source: asset.source },
  };
}
