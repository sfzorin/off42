// DOC42 and XLS42 templates (DESIGN.md, "Templates"; canvas page 4a), the same six of each as the Mac
// (Sources/DOC42/Templates.swift, Sources/XLS42/Templates.swift). They appear in the templates window after the blank
// card, with category chips; a card opens a new untitled file built through the engine: documents as styled HTML
// converted to DOCX by the document core, workbooks as edit commands on a new workbook (formulas work). Body text is
// English, Russian or Turkish (English for the other interface languages); names and categories are translated.
import { el } from '../dom';
import { call } from '../engine';
import { language, t } from '../i18n';
import { icon } from '../icons';
import { type FileApp, mayDiscard, navigate, openEditor } from '../shell/app';
import { busy } from '../shell/ui';

/** Body text in the interface language: English, Russian or Turkish. */
const tx = (en: string, ru: string, tr: string) => (language === 'ru' ? ru : language === 'tr' ? tr : en);
const locale = () => (language === 'ru' || language === 'tr' ? language : language === 'en' ? 'en-GB' : language);
const today = () => new Intl.DateTimeFormat(locale(), { dateStyle: 'long' }).format(new Date());
const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

type Template = { id: string; name: string; about: string; category: string; build: () => Promise<Uint8Array>; preview: () => Promise<HTMLElement> };

// MARK: - Documents

type Para = { text: string; kind?: 'title' | 'h1' | 'h2' | 'h3' | 'body'; align?: 'center' | 'right'; bold?: boolean; color?: string; size?: number;
  after?: number; html?: string };

function docHtml(paras: Para[]): string {
  const body = paras.map((p) => {
    const kind = p.kind ?? 'body';
    const style = [
      p.align ? `text-align:${p.align}` : '',
      p.color ? `color:${p.color}` : '',
      p.size ? `font-size:${p.size}pt` : kind === 'title' ? 'font-size:26pt' : '',
      p.bold || kind === 'title' ? 'font-weight:bold' : '',
      `margin-bottom:${p.after ?? (kind === 'body' ? 8 : 6)}pt`,
    ].filter(Boolean).join(';');
    const tag = kind === 'h1' || kind === 'h2' || kind === 'h3' ? kind : 'p';
    return `<${tag} style="${style}">${p.html ?? esc(p.text)}</${tag}>`;
  }).join('');
  return `<!doctype html><html><head><meta charset="utf-8"></head><body>${body}</body></html>`;
}

const grey = '#555555';
function signatures(left: string, right: string): Para[] {
  // One line per party (the Mac sets the two side by side on a tab stop; HTML import has no tab stops).
  return [{ text: `${left}: ______________________`, after: 18 }, { text: `${right}: ______________________` }];
}

function letter(): Para[] {
  return [
    { text: tx('Your Company', 'Ваша компания', 'Şirketiniz'), bold: true, color: '#175AD6', size: 16, after: 2 },
    { text: tx('Street, building · City, postcode', 'Улица, дом · Город, индекс', 'Cadde, bina · Şehir, posta kodu'), color: grey, size: 10, after: 0 },
    { text: tx('+1 000 000 00 00 · mail@example.com', '+7 000 000-00-00 · mail@example.com', '+90 000 000 00 00 · mail@example.com'), color: grey, size: 10, after: 28 },
    { text: today(), align: 'right', after: 18 },
    { text: tx('Recipient name', 'Имя получателя', 'Alıcının adı'), bold: true, after: 0 },
    { text: tx('Position, organisation', 'Должность, организация', 'Görevi, kurum'), after: 0 },
    { text: tx('Address', 'Адрес', 'Adres'), after: 22 },
    { text: tx('Subject: what the letter is about', 'Тема: о чём письмо', 'Konu: mektubun konusu'), bold: true, after: 14 },
    { text: tx('Dear Ms Smith,', 'Уважаемая Анна Петровна!', 'Sayın Ayşe Hanım,'), after: 10 },
    { text: tx('Start with why you are writing. Keep the first paragraph to one or two sentences so the reader knows at once what you need.',
      'Начните с того, зачем вы пишете. Первый абзац — одно-два предложения, чтобы читатель сразу понял, что вам нужно.',
      'Neden yazdığınızla başlayın. İlk paragrafı bir iki cümlede tutun; okuyan neye ihtiyacınız olduğunu hemen anlasın.') },
    { text: tx('Give the details in the second paragraph: dates, amounts, references to earlier letters or contracts.',
      'Во втором абзаце — подробности: даты, суммы, ссылки на прошлые письма или договоры.',
      'İkinci paragrafta ayrıntıları verin: tarihler, tutarlar, önceki yazışmalara veya sözleşmelere atıflar.') },
    { text: tx('Finish with the next step you expect and how to reach you.',
      'Закончите следующим шагом, которого вы ждёте, и тем, как с вами связаться.',
      'Beklediğiniz bir sonraki adımla ve size nasıl ulaşılacağıyla bitirin.'), after: 22 },
    { text: tx('Sincerely,', 'С уважением,', 'Saygılarımla,'), after: 30 },
    { text: tx('Your Name', 'Ваше Имя', 'Adınız Soyadınız'), bold: true, after: 0 },
    { text: tx('Position', 'Должность', 'Göreviniz') },
  ];
}

function contract(): Para[] {
  const sections: [string, string][] = [
    [tx('1. Subject of the contract', '1. Предмет договора', '1. Sözleşmenin konusu'),
      tx('The Supplier delivers and the Buyer accepts and pays for the goods listed in the specification.',
        'Поставщик передаёт, а Покупатель принимает и оплачивает товар по спецификации.',
        'Tedarikçi, şartnamede belirtilen malları teslim eder; Alıcı teslim alır ve bedelini öder.')],
    [tx('2. Price and payment', '2. Цена и порядок расчётов', '2. Bedel ve ödeme'),
      tx('The total price is ______. Payment within 10 banking days of delivery.',
        'Общая цена договора составляет ______. Оплата в течение 10 банковских дней после поставки.',
        'Toplam bedel ______\'dir. Ödeme, teslimattan sonraki 10 iş günü içinde yapılır.')],
    [tx('3. Term', '3. Срок действия', '3. Süre'),
      tx('The contract is valid from signing until the parties have met their obligations.',
        'Договор действует с момента подписания до полного исполнения обязательств.',
        'Sözleşme imzalandığı andan tarafların yükümlülüklerini yerine getirmesine kadar geçerlidir.')],
  ];
  return [
    { text: tx('Contract No. ___', 'Договор № ___', 'Sözleşme No. ___'), kind: 'h1', align: 'center', after: 4 },
    { text: tx('for the supply of goods', 'поставки товара', 'mal tedariki hakkında'), align: 'center', after: 18 },
    { text: `${tx('City', 'г. Город', 'Şehir')}\t\t\t\t\t\t${today()}`, after: 16 },
    { text: tx('Company A, represented by its Director, hereinafter the Supplier, and Company B, represented by its Director, hereinafter the Buyer, have agreed as follows.',
      'ООО «Компания А» в лице директора, далее — Поставщик, и ООО «Компания Б» в лице директора, далее — Покупатель, заключили настоящий договор о нижеследующем.',
      'A Şirketi, Müdürü tarafından temsil edilen, bundan böyle Tedarikçi, ve B Şirketi, Müdürü tarafından temsil edilen, bundan böyle Alıcı, aşağıdaki hususlarda anlaşmıştır.') },
    ...sections.flatMap(([heading, line]): Para[] => [{ text: heading, kind: 'h3' }, { text: line }]),
    { text: tx('4. Signatures', '4. Подписи сторон', '4. İmzalar'), kind: 'h3', after: 28 },
    ...signatures(tx('Supplier', 'Поставщик', 'Tedarikçi'), tx('Buyer', 'Покупатель', 'Alıcı')),
  ];
}

function resume(): Para[] {
  const job = (period: [string, string, string]): Para[] => [
    { text: tx(...period), bold: true, after: 2 },
    { text: tx('What you were responsible for and one result with a number.', 'За что отвечали и один результат в цифрах.', 'Neden sorumlu olduğunuz ve rakamla bir sonuç.') },
  ];
  return [
    { text: tx('Your Name', 'Ваше Имя', 'Adınız Soyadınız'), kind: 'title', after: 2 },
    { text: tx('Position you are looking for', 'Желаемая должность', 'Aradığınız pozisyon'), color: grey, size: 14, after: 4 },
    { text: `+1 000 000 00 00 · mail@example.com · ${tx('City', 'Город', 'Şehir')}`, color: grey, size: 10, after: 14 },
    { text: tx('Experience', 'Опыт работы', 'Deneyim'), kind: 'h2' },
    ...job(['Company · Position · 2022–now', 'Компания · Должность · 2022 — сейчас', 'Şirket · Pozisyon · 2022–günümüz']),
    ...job(['Company · Position · 2018–2022', 'Компания · Должность · 2018–2022', 'Şirket · Pozisyon · 2018–2022']),
    { text: tx('Education', 'Образование', 'Eğitim'), kind: 'h2' },
    { text: tx('University · Degree · Year', 'Университет · Специальность · Год', 'Üniversite · Bölüm · Yıl') },
    { text: tx('Skills', 'Навыки', 'Beceriler'), kind: 'h2' },
    { text: tx('Languages, software, certificates.', 'Языки, программы, сертификаты.', 'Diller, yazılımlar, sertifikalar.') },
  ];
}

function report(): Para[] {
  return [
    { text: tx('Quarterly Report', 'Отчёт за квартал', 'Üç Aylık Rapor'), kind: 'title', after: 2 },
    { text: tx('Department · Period', 'Подразделение · Период', 'Birim · Dönem'), color: grey, size: 14, after: 18 },
    { text: tx('Summary', 'Кратко', 'Özet'), kind: 'h1' },
    { text: tx('Three sentences: what happened, what it means and what you propose.', 'Три предложения: что произошло, что это значит и что вы предлагаете.',
      'Üç cümle: ne oldu, ne anlama geliyor ve ne öneriyorsunuz.') },
    { text: tx('Results', 'Результаты', 'Sonuçlar'), kind: 'h1' },
    { text: tx('Key figures compared with the previous period and the plan.', 'Ключевые показатели в сравнении с прошлым периодом и планом.',
      'Önceki dönem ve planla karşılaştırmalı temel göstergeler.') },
    { text: tx('What went well', 'Что получилось', 'İyi gidenler'), kind: 'h2' },
    { text: tx('Two or three points with facts.', 'Два-три пункта с фактами.', 'Olgularla iki üç madde.') },
    { text: tx('What to improve', 'Что улучшить', 'Geliştirilecekler'), kind: 'h2' },
    { text: tx('Two or three points with causes.', 'Два-три пункта с причинами.', 'Nedenleriyle iki üç madde.') },
    { text: tx('Next steps', 'Следующие шаги', 'Sonraki adımlar'), kind: 'h1' },
    { text: tx('Who does what, and by when.', 'Кто, что и к какому сроку делает.', 'Kim, neyi, ne zamana kadar yapacak.') },
  ];
}

function memo(): Para[] {
  const rows: [string, string][] = [
    [tx('To:', 'Кому:', 'Kime:'), tx('Name, position', 'Имя, должность', 'Ad, görev')],
    [tx('From:', 'От кого:', 'Kimden:'), tx('Name, position', 'Имя, должность', 'Ad, görev')],
    [tx('Date:', 'Дата:', 'Tarih:'), today()],
    [tx('Subject:', 'Тема:', 'Konu:'), tx('In a few words', 'В нескольких словах', 'Birkaç kelimeyle')],
  ];
  return [
    { text: tx('Memo', 'Служебная записка', 'İç Yazışma'), kind: 'h1', after: 14 },
    ...rows.map(([k, v]): Para => ({ text: `${k}\t${v}`, html: `<b>${esc(k)}</b>\t${esc(v)}`, after: 2 })),
    { text: '', after: 8 },
    { text: tx('State the matter and what you ask for. Give background only as far as the reader needs it to decide.',
      'Изложите вопрос и свою просьбу. Предысторию давайте настолько, насколько она нужна для решения.',
      'Konuyu ve talebinizi belirtin. Arka planı yalnızca okuyanın karar vermesi için gerektiği kadar verin.') },
  ];
}

function minutes(): Para[] {
  return [
    { text: tx('Meeting Minutes', 'Протокол встречи', 'Toplantı Tutanağı'), kind: 'h1', after: 4 },
    { text: `${today()} · ${tx('Room or video call', 'Переговорная или видеосвязь', 'Toplantı odası veya görüntülü görüşme')}`, color: grey, after: 14 },
    { text: tx('Attendees', 'Участники', 'Katılımcılar'), kind: 'h3' },
    { text: tx('Names and roles.', 'Имена и роли.', 'Adlar ve roller.') },
    { text: tx('Agenda', 'Повестка', 'Gündem'), kind: 'h3' },
    { text: tx('1. First question', '1. Первый вопрос', '1. Birinci konu'), after: 2 },
    { text: tx('2. Second question', '2. Второй вопрос', '2. İkinci konu') },
    { text: tx('Decisions', 'Решения', 'Kararlar'), kind: 'h3' },
    { text: tx('What was decided on each question.', 'Что решили по каждому вопросу.', 'Her konuda ne karar verildi.') },
    { text: tx('Action items', 'Поручения', 'Görevler'), kind: 'h3' },
    { text: tx('Task — owner — due date', 'Задача — ответственный — срок', 'Görev — sorumlu — tarih') },
  ];
}

/** A page-shaped preview of a template's HTML (our own constant text), scaled into the card. */
function docPreview(paras: Para[]): HTMLElement {
  const page = el('div', { className: 'tpl-doc' });
  page.innerHTML = docHtml(paras).replace(/^.*<body[^>]*>|<\/body>.*$/gs, '');
  return el('span', { className: 'tpl-paper' }, page);
}

export function docTemplates(): Template[] {
  const make = (id: string, category: string, paras: () => Para[]): Template => ({
    id, name: t(`tpl.${id}`), about: t(`tpl.${id}.about`), category,
    build: () => call<Uint8Array>('documentConvert', new TextEncoder().encode(docHtml(paras())), 'html', 'docx', false),
    preview: async () => docPreview(paras()),
  });
  return [
    make('letter', 'letters', letter), make('contract', 'contracts', contract), make('resume', 'personal', resume),
    make('report', 'reports', report), make('memo', 'letters', memo), make('minutes', 'reports', minutes),
  ];
}

// MARK: - Spreadsheets

type Cmd = Record<string, unknown>;
const GREEN = '#2E9E5C', BAND = '#E8F5EB', MONEY = '#,##0.00';

class Sheet {
  commands: Cmd[] = [];
  constructor(name: string) { this.commands.push({ command: 'rename_sheet', sheet: 0, name }); }
  put(a1: string, input: string, o: { bold?: boolean; size?: number; fill?: string; color?: string; format?: string; align?: string } = {}) {
    const range = a1;
    this.commands.push({ command: 'set_cells', sheet: 0, range, values: [[input]] });
    if (o.bold) this.commands.push({ command: 'set_text_style', sheet: 0, range, bold: true });
    const format: Cmd = {};
    if (o.size) format.font_size = o.size;
    if (o.color) format.color = o.color;
    if (o.fill) format.background = o.fill;
    if (o.align) format.align = o.align;
    if (Object.keys(format).length) this.commands.push({ command: 'set_cell_format', sheet: 0, range, ...format });
    if (o.format) this.commands.push({ command: 'set_number_format', sheet: 0, range, format: o.format });
  }
  header(row: number, titles: string[], from = 0) {
    titles.forEach((title, i) => this.put(`${col(from + i)}${row}`, title, { bold: true, fill: BAND }));
  }
  widths(points: number[]) {
    points.forEach((w, i) => this.commands.push({ command: 'set_column_width', sheet: 0, column: col(i), width: w }));
  }
}
const col = (i: number) => String.fromCharCode(65 + i);
const months = () => Array.from({ length: 12 }, (_, m) => new Intl.DateTimeFormat(locale(), { month: 'short' }).format(new Date(2026, m, 1)).replace('.', ''));
const weekdays = () => Array.from({ length: 7 }, (_, d) => new Intl.DateTimeFormat(locale(), { weekday: 'short' }).format(new Date(2026, 10, 30 + d)));

function budget(): Sheet {
  const b = new Sheet(tx('Budget', 'Бюджет', 'Bütçe'));
  b.widths([170, 90, 90, 90]);
  b.put('A1', tx('Monthly Budget', 'Бюджет на месяц', 'Aylık Bütçe'), { bold: true, size: 16, color: GREEN });
  const heads = (first: string) => [first, tx('Plan', 'План', 'Plan'), tx('Actual', 'Факт', 'Gerçek'), tx('Difference', 'Разница', 'Fark')];
  b.header(3, heads(tx('Income', 'Доходы', 'Gelir')));
  [[tx('Salary', 'Зарплата', 'Maaş'), '3000', '3000'], [tx('Other', 'Прочее', 'Diğer'), '200', '150']].forEach((row, i) => {
    const r = 4 + i;
    b.put(`A${r}`, row[0]); b.put(`B${r}`, row[1], { format: MONEY }); b.put(`C${r}`, row[2], { format: MONEY });
    b.put(`D${r}`, `=C${r}-B${r}`, { format: MONEY });
  });
  b.put('A6', tx('Total income', 'Итого доходы', 'Toplam gelir'), { bold: true });
  for (const c of ['B', 'C', 'D']) b.put(`${c}6`, `=SUM(${c}4:${c}5)`, { bold: true, format: MONEY });
  b.header(8, heads(tx('Expenses', 'Расходы', 'Giderler')));
  [[tx('Housing', 'Жильё', 'Konut'), '1000', '1000'], [tx('Food', 'Еда', 'Gıda'), '600', '640'], [tx('Transport', 'Транспорт', 'Ulaşım'), '200', '180'],
    [tx('Leisure', 'Отдых', 'Eğlence'), '300', '260'], [tx('Savings', 'Накопления', 'Birikim'), '500', '500']].forEach((row, i) => {
    const r = 9 + i;
    b.put(`A${r}`, row[0]); b.put(`B${r}`, row[1], { format: MONEY }); b.put(`C${r}`, row[2], { format: MONEY });
    b.put(`D${r}`, `=B${r}-C${r}`, { format: MONEY });
  });
  b.put('A14', tx('Total expenses', 'Итого расходы', 'Toplam gider'), { bold: true });
  for (const c of ['B', 'C', 'D']) b.put(`${c}14`, `=SUM(${c}9:${c}13)`, { bold: true, format: MONEY });
  b.put('A16', tx('Balance', 'Остаток', 'Bakiye'), { bold: true, size: 13 });
  b.put('C16', '=C6-C14', { bold: true, size: 13, color: GREEN, format: MONEY });
  return b;
}

function invoice(): Sheet {
  const b = new Sheet(tx('Invoice', 'Счёт', 'Fatura'));
  b.widths([30, 220, 60, 90, 100]);
  b.put('A1', tx('Invoice No. 1', 'Счёт № 1', 'Fatura No. 1'), { bold: true, size: 16 });
  b.put('D1', tx('Date', 'Дата', 'Tarih'), { color: '#555555', align: 'right' });
  b.put('E1', '=TODAY()', { format: 'dd.mm.yyyy' });
  b.put('A3', tx('Seller:', 'Продавец:', 'Satıcı:'), { bold: true }); b.put('B3', tx('Your company, address, tax number', 'Ваша компания, адрес, ИНН', 'Şirketiniz, adres, vergi no.'));
  b.put('A4', tx('Buyer:', 'Покупатель:', 'Alıcı:'), { bold: true }); b.put('B4', tx('Client, address', 'Клиент, адрес', 'Müşteri, adres'));
  b.header(6, ['#', tx('Item', 'Наименование', 'Ürün'), tx('Qty', 'Кол-во', 'Adet'), tx('Price', 'Цена', 'Fiyat'), tx('Amount', 'Сумма', 'Tutar')]);
  [[tx('Consulting', 'Консультация', 'Danışmanlık'), '2', '150'], [tx('Design', 'Дизайн', 'Tasarım'), '1', '400'],
    [tx('Support, month', 'Поддержка, месяц', 'Destek, ay'), '3', '90']].forEach((item, i) => {
    const r = 7 + i;
    b.put(`A${r}`, String(i + 1)); b.put(`B${r}`, item[0]); b.put(`C${r}`, item[1]); b.put(`D${r}`, item[2], { format: MONEY });
    b.put(`E${r}`, `=C${r}*D${r}`, { format: MONEY });
  });
  b.put('D11', tx('Total', 'Итого', 'Toplam'), { bold: true, align: 'right' });
  b.put('E11', '=SUM(E7:E10)', { bold: true, fill: BAND, format: MONEY });
  return b;
}

function expenses(): Sheet {
  const b = new Sheet(tx('Expenses', 'Расходы', 'Giderler'));
  b.widths([80, 170, 110, 90]);
  b.put('A1', tx('Expense Tracker', 'Учёт расходов', 'Gider Takibi'), { bold: true, size: 16, color: GREEN });
  b.header(3, [tx('Date', 'Дата', 'Tarih'), tx('What', 'На что', 'Ne için'), tx('Category', 'Категория', 'Kategori'), tx('Amount', 'Сумма', 'Tutar')]);
  const food = tx('Food', 'Еда', 'Gıda'), transport = tx('Transport', 'Транспорт', 'Ulaşım'), home = tx('Home', 'Дом', 'Ev');
  const groceries = tx('Groceries', 'Продукты', 'Market');
  [['2026-12-01', groceries, food, '54.20'], ['2026-12-02', tx('Metro card', 'Проездной', 'Metro kartı'), transport, '30'],
    ['2026-12-04', tx('Light bulbs', 'Лампочки', 'Ampuller'), home, '12.50'], ['2026-12-06', groceries, food, '61.80']].forEach((row, i) => {
    const r = 4 + i;
    b.put(`A${r}`, row[0], { format: 'dd.mm.yyyy' }); b.put(`B${r}`, row[1]); b.put(`C${r}`, row[2]); b.put(`D${r}`, row[3], { format: MONEY });
  });
  b.put('C10', tx('Total', 'Итого', 'Toplam'), { bold: true });
  b.put('D10', '=SUM(D4:D9)', { bold: true, format: MONEY });
  b.header(12, [tx('Category', 'Категория', 'Kategori'), tx('Amount', 'Сумма', 'Tutar')], 2);
  [food, transport, home].forEach((cat, i) => {
    const r = 13 + i;
    b.put(`C${r}`, cat);
    b.put(`D${r}`, `=SUMIF(C4:C9,C${r},D4:D9)`, { format: MONEY });
  });
  return b;
}

function vacations(): Sheet {
  const b = new Sheet(tx('Vacations', 'Отпуска', 'İzinler'));
  b.widths([150, 60, ...Array(12).fill(34)]);
  b.put('A1', tx('Vacation Schedule', 'График отпусков', 'İzin Planı'), { bold: true, size: 16 });
  b.header(3, [tx('Employee', 'Сотрудник', 'Çalışan'), tx('Days', 'Дней', 'Gün'), ...months()]);
  ([[tx('Employee 1', 'Сотрудник 1', 'Çalışan 1'), [6, 7]], [tx('Employee 2', 'Сотрудник 2', 'Çalışan 2'), [7]],
    [tx('Employee 3', 'Сотрудник 3', 'Çalışan 3'), [1, 8]], [tx('Employee 4', 'Сотрудник 4', 'Çalışan 4'), [11]]] as [string, number[]][]).forEach(([name, ms], i) => {
    const r = 4 + i;
    b.put(`A${r}`, name);
    for (const m of ms) b.put(`${col(2 + m)}${r}`, '14', { fill: '#BFDEFF', align: 'center' });
    b.put(`B${r}`, `=SUM(C${r}:N${r})`, { bold: true });
  });
  return b;
}

function timesheet(): Sheet {
  const b = new Sheet(tx('Timesheet', 'Табель', 'Puantaj'));
  b.widths([150, ...Array(7).fill(40), 60]);
  b.put('A1', tx('Timesheet', 'Табель учёта времени', 'Puantaj Çizelgesi'), { bold: true, size: 16 });
  b.header(3, [tx('Employee', 'Сотрудник', 'Çalışan'), ...weekdays(), tx('Total', 'Итого', 'Toplam')]);
  for (let i = 0; i < 5; i++) {
    const r = 4 + i;
    b.put(`A${r}`, tx(`Employee ${i + 1}`, `Сотрудник ${i + 1}`, `Çalışan ${i + 1}`));
    for (let d = 0; d < 5; d++) b.put(`${col(1 + d)}${r}`, '8', { align: 'center' });
    b.put(`I${r}`, `=SUM(B${r}:H${r})`, { bold: true, align: 'center' });
  }
  b.put('A9', tx('Total', 'Итого', 'Toplam'), { bold: true });
  for (const c of ['B', 'C', 'D', 'E', 'F', 'G', 'H', 'I']) b.put(`${c}9`, `=SUM(${c}4:${c}8)`, { bold: true, fill: BAND, align: 'center' });
  return b;
}

function todo(): Sheet {
  const b = new Sheet(tx('To-Do', 'Задачи', 'Yapılacaklar'));
  b.widths([50, 260, 90, 90]);
  b.put('A1', tx('To-Do List', 'Список задач', 'Yapılacaklar Listesi'), { bold: true, size: 16, color: GREEN });
  b.header(3, [tx('Done', 'Готово', 'Bitti'), tx('Task', 'Задача', 'Görev'), tx('Due', 'Срок', 'Tarih'), tx('Who', 'Кто', 'Kim')]);
  [tx('Pay the bills', 'Оплатить счета', 'Faturaları öde'), tx('Book the dentist', 'Записаться к стоматологу', 'Diş hekimine randevu al'),
    tx('Buy a present', 'Купить подарок', 'Hediye al'), tx('Call the bank', 'Позвонить в банк', 'Bankayı ara')].forEach((task, i) => {
    const r = 4 + i;
    if (i === 0) b.put(`A${r}`, '1', { color: GREEN, align: 'center' });
    b.put(`B${r}`, task);
    b.put(`C${r}`, `=TODAY()+${i * 3 + 1}`, { format: 'dd.mm.yyyy' });
  });
  b.put('B10', tx('Done', 'Сделано', 'Tamamlanan'), { bold: true });
  b.put('C10', '=SUM(A4:A9)&" / "&COUNTA(B4:B9)', { bold: true });
  return b;
}

type Read = { values: string[][]; styles?: Record<string, { bold?: boolean; background?: string; color?: string }> };

/** Builds the workbook in a scratch session; returns its XLSX bytes and the first rows' shown values for the preview. */
async function buildSheet(sheet: Sheet, rows = 0): Promise<{ bytes: Uint8Array; read?: Read }> {
  const id = await call<number>('editNew', 'spreadsheet');
  try {
    const commands = rows ? [...sheet.commands, { command: 'read_cells', sheet: 0, range: `A1:F${rows}` }] : sheet.commands;
    const results = JSON.parse(await call<string>('editApply', id, JSON.stringify(commands))) as unknown[];
    const bytes = await call<Uint8Array>('editSave', id, 'xlsx', false);
    return { bytes, read: rows ? results.at(-1) as Read : undefined };
  } finally {
    void call('editClose', id).catch(() => {});
  }
}

async function sheetPreview(sheet: Sheet): Promise<HTMLElement> {
  const { read } = await buildSheet(sheet, 16);
  const table = el('table', { className: 'tpl-grid' });
  read!.values.forEach((row, r) => {
    const tr = el('tr');
    row.forEach((value, c) => {
      const style = read!.styles?.[`${col(c)}${r + 1}`];
      const td = el('td', { textContent: value });
      if (style?.bold) td.style.fontWeight = '700';
      if (style?.background) td.style.background = style.background;
      if (style?.color) td.style.color = style.color;
      tr.append(td);
    });
    table.append(tr);
  });
  return el('span', { className: 'tpl-paper sheet' }, table);
}

export function sheetTemplates(): Template[] {
  const make = (id: string, category: string, sheet: () => Sheet): Template => ({
    id, name: t(`tpl.${id}`), about: t(`tpl.${id}.about`), category,
    build: async () => (await buildSheet(sheet())).bytes,
    preview: () => sheetPreview(sheet()),
  });
  return [
    make('budget', 'finance', budget), make('invoice', 'finance', invoice), make('expenses', 'finance', expenses),
    make('vacations', 'work', vacations), make('timesheet', 'work', timesheet), make('todo', 'home', todo),
  ];
}

// MARK: - Cards in the templates window

/** Adds the template cards (with category chips) after the blank card of DOC42's or XLS42's templates window. */
export function setupTemplates(app: FileApp, templates: () => Template[], categories: string[]) {
  const pane = app.newPane;
  const cards = pane?.querySelector('.new-cards');
  if (!pane || !cards) return;
  const list = templates();
  let chosen = 'all';
  const chips = el('div', { className: 'tpl-cats', role: 'radiogroup', aria: { label: t('home.templates') } });
  const filter = () => {
    for (const card of cards.querySelectorAll<HTMLElement>('.tpl-card')) card.hidden = chosen !== 'all' && card.dataset.category !== chosen;
    for (const chip of chips.children) chip.setAttribute('aria-checked', String((chip as HTMLElement).dataset.category === chosen));
  };
  for (const category of ['all', ...categories]) {
    const chip = el('button', { type: 'button', role: 'radio', className: 'tpl-cat', dataset: { category },
      textContent: t(category === 'all' ? 'tpl.all' : `tpl.cat.${category}`) });
    chip.addEventListener('click', () => { chosen = category; filter(); });
    chips.append(chip);
  }
  pane.prepend(chips);
  for (const template of list) {
    const art = el('span', { className: 'new-card-art' });
    const card = el('button', { type: 'button', className: 'new-card tpl-card', dataset: { template: template.id, category: template.category },
      aria: { label: `${template.name}, ${template.about}` } },
    art, el('span', { className: 'new-card-label', textContent: template.name }),
    el('span', { className: 'new-card-text', textContent: template.about }));
    let previewed = false;
    const preview = () => {
      if (previewed) return;
      previewed = true;
      void template.preview().then((node) => art.replaceChildren(node), () => art.replaceChildren(icon('warn')));
    };
    // Previews are drawn when the window first shows the card.
    new IntersectionObserver((entries, observer) => {
      if (entries.some((e) => e.isIntersecting)) { preview(); observer.disconnect(); }
    }).observe(card);
    card.addEventListener('click', () => busy(card, async () => {
      const bytes = await template.build();
      card.closest('dialog')?.close();
      navigate(app.id);
      if (!(await mayDiscard(app))) return;
      // A new untitled file with the template's content (not a file on disk yet).
      await openEditor(app, { name: `${template.name}.${app.blank!.ext}`, bytes, blank: true });
    }));
    cards.append(card);
  }
  filter();
}
