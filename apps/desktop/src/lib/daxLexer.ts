/**
 * v0.12 Rodada 2, Frente D1: small standalone DAX TOKENIZER for
 * `src/lib/model/dependencyGraph.ts` (extracting [Column]/'Table' references
 * from a formula to build the dependency graph and to rename references).
 * It is a straight copy of the tokenizer half of `src/engine/expr/lexer.ts`
 * (no parser, no evaluator) so the dependency graph never imports
 * `src/engine/**`. Behavior is unchanged: same token types, same escaping
 * rules for `[...]`/'...'/"...", same keyword table.
 */
import { DaxError } from './errors';

export type TokenType =
  | 'NUMBER'
  | 'STRING'
  | 'IDENTIFIER'
  | 'COLUMN_REF'
  | 'TABLE_REF'
  | 'OP_ADD'
  | 'OP_SUB'
  | 'OP_MUL'
  | 'OP_DIV'
  | 'OP_MOD'
  | 'OP_POW'
  | 'OP_CONCAT'
  | 'OP_EQ'
  | 'OP_EXACT_EQ'
  | 'OP_NEQ'
  | 'OP_LT'
  | 'OP_LTE'
  | 'OP_GT'
  | 'OP_GTE'
  | 'OP_AND'
  | 'OP_OR'
  | 'KW_NOT'
  | 'KW_IN'
  | 'KW_VAR'
  | 'KW_RETURN'
  | 'KW_TRUE'
  | 'KW_FALSE'
  | 'KW_BLANK'
  | 'LPAREN'
  | 'RPAREN'
  | 'LBRACE'
  | 'RBRACE'
  | 'COMMA'
  | 'SEMICOLON'
  | 'EOF';

export interface SourcePosition {
  line: number;
  column: number;
  offset: number;
}

export interface Token {
  type: TokenType;
  value: string;
  raw: string;
  start: SourcePosition;
  end: SourcePosition;
  isPercent?: boolean;
}

export interface LexerOptions {
  dialect?: 'dax' | 'column';
  locale?: 'pt-BR' | 'en-US' | 'auto';
  knownColumnNames?: string[];
}

export class Lexer {
  private input: string;
  private pos = 0;
  private line = 1;
  private col = 1;
  private dialect: 'dax' | 'column';

  constructor(input: string, options: LexerOptions = {}) {
    this.input = input;
    this.dialect = options.dialect || 'dax';

    if (this.dialect === 'column') {
      const trimmed = this.input.trimStart();
      if (trimmed.startsWith('=')) {
        const offset = this.input.indexOf('=') + 1;
        this.input = ' '.repeat(offset) + this.input.slice(offset);
      } else if (trimmed.toLowerCase().startsWith('fx=')) {
        const offset = this.input.toLowerCase().indexOf('fx=') + 3;
        this.input = ' '.repeat(offset) + this.input.slice(offset);
      }
    }
  }

  private current(): string {
    return this.pos < this.input.length ? this.input[this.pos] : '';
  }

  private peek(offset = 1): string {
    const idx = this.pos + offset;
    return idx < this.input.length ? this.input[idx] : '';
  }

  private advance(): string {
    const ch = this.current();
    this.pos++;
    if (ch === '\n') {
      this.line++;
      this.col = 1;
    } else {
      this.col++;
    }
    return ch;
  }

  private getPos(): SourcePosition {
    return { line: this.line, column: this.col, offset: this.pos };
  }

  private skipWhitespaceAndComments(): void {
    while (this.pos < this.input.length) {
      const ch = this.current();

      if (ch === ' ' || ch === '\t' || ch === '\r' || ch === '\n') {
        this.advance();
        continue;
      }

      if (ch === '/' && this.peek() === '/') {
        this.advance();
        this.advance();
        while (this.pos < this.input.length && this.current() !== '\n') {
          this.advance();
        }
        continue;
      }

      if (ch === '-' && this.peek() === '-') {
        this.advance();
        this.advance();
        while (this.pos < this.input.length && this.current() !== '\n') {
          this.advance();
        }
        continue;
      }

      if (ch === '/' && this.peek() === '*') {
        const startPos = this.getPos();
        this.advance();
        this.advance();
        let closed = false;
        while (this.pos < this.input.length) {
          if (this.current() === '*' && this.peek() === '/') {
            this.advance();
            this.advance();
            closed = true;
            break;
          }
          this.advance();
        }
        if (!closed) {
          throw new DaxError('Syntax', 'Comentário de bloco /* ... */ não foi fechado', {
            location: { line: startPos.line, column: startPos.column },
            snippet: '/*',
          });
        }
        continue;
      }

      break;
    }
  }

  public tokenize(): Token[] {
    const tokens: Token[] = [];

    while (true) {
      this.skipWhitespaceAndComments();

      if (this.pos >= this.input.length) {
        tokens.push({ type: 'EOF', value: '', raw: '', start: this.getPos(), end: this.getPos() });
        break;
      }

      const start = this.getPos();
      const ch = this.current();

      if (ch === '[') {
        tokens.push(this.scanBracketedIdentifier());
        continue;
      }

      if (ch === "'") {
        tokens.push(this.scanSingleQuotedToken());
        continue;
      }

      if (ch === '"') {
        tokens.push(this.scanDoubleQuotedString());
        continue;
      }

      if (this.isDigit(ch) || (ch === '.' && this.isDigit(this.peek()))) {
        tokens.push(this.scanNumber());
        continue;
      }

      const twoChar = ch + this.peek();
      if (twoChar === '==') { this.advance(); this.advance(); tokens.push({ type: 'OP_EXACT_EQ', value: '==', raw: '==', start, end: this.getPos() }); continue; }
      if (twoChar === '<>') { this.advance(); this.advance(); tokens.push({ type: 'OP_NEQ', value: '<>', raw: '<>', start, end: this.getPos() }); continue; }
      if (twoChar === '<=') { this.advance(); this.advance(); tokens.push({ type: 'OP_LTE', value: '<=', raw: '<=', start, end: this.getPos() }); continue; }
      if (twoChar === '>=') { this.advance(); this.advance(); tokens.push({ type: 'OP_GTE', value: '>=', raw: '>=', start, end: this.getPos() }); continue; }
      if (twoChar === '&&') { this.advance(); this.advance(); tokens.push({ type: 'OP_AND', value: '&&', raw: '&&', start, end: this.getPos() }); continue; }
      if (twoChar === '||') { this.advance(); this.advance(); tokens.push({ type: 'OP_OR', value: '||', raw: '||', start, end: this.getPos() }); continue; }

      switch (ch) {
        case '+': this.advance(); tokens.push({ type: 'OP_ADD', value: '+', raw: '+', start, end: this.getPos() }); continue;
        case '-': this.advance(); tokens.push({ type: 'OP_SUB', value: '-', raw: '-', start, end: this.getPos() }); continue;
        case '*': this.advance(); tokens.push({ type: 'OP_MUL', value: '*', raw: '*', start, end: this.getPos() }); continue;
        case '/': this.advance(); tokens.push({ type: 'OP_DIV', value: '/', raw: '/', start, end: this.getPos() }); continue;
        case '%': this.advance(); tokens.push({ type: 'OP_MOD', value: '%', raw: '%', start, end: this.getPos() }); continue;
        case '^': this.advance(); tokens.push({ type: 'OP_POW', value: '^', raw: '^', start, end: this.getPos() }); continue;
        case '&': this.advance(); tokens.push({ type: 'OP_CONCAT', value: '&', raw: '&', start, end: this.getPos() }); continue;
        case '=': this.advance(); tokens.push({ type: 'OP_EQ', value: '=', raw: '=', start, end: this.getPos() }); continue;
        case '<': this.advance(); tokens.push({ type: 'OP_LT', value: '<', raw: '<', start, end: this.getPos() }); continue;
        case '>': this.advance(); tokens.push({ type: 'OP_GT', value: '>', raw: '>', start, end: this.getPos() }); continue;
        case '(': this.advance(); tokens.push({ type: 'LPAREN', value: '(', raw: '(', start, end: this.getPos() }); continue;
        case ')': this.advance(); tokens.push({ type: 'RPAREN', value: ')', raw: ')', start, end: this.getPos() }); continue;
        case '{': this.advance(); tokens.push({ type: 'LBRACE', value: '{', raw: '{', start, end: this.getPos() }); continue;
        case '}': this.advance(); tokens.push({ type: 'RBRACE', value: '}', raw: '}', start, end: this.getPos() }); continue;
        case ',': this.advance(); tokens.push({ type: 'COMMA', value: ',', raw: ',', start, end: this.getPos() }); continue;
        case ';': this.advance(); tokens.push({ type: 'SEMICOLON', value: ';', raw: ';', start, end: this.getPos() }); continue;
      }

      if (this.isIdentifierStart(ch)) {
        tokens.push(this.scanIdentifier());
        continue;
      }

      throw new DaxError('Syntax', `Caractere inesperado: "${ch}"`, {
        location: { line: start.line, column: start.column },
        snippet: ch,
      });
    }

    return tokens;
  }

  private isDigit(ch: string): boolean {
    return ch >= '0' && ch <= '9';
  }

  private isIdentifierStart(ch: string): boolean {
    return (
      (ch >= 'a' && ch <= 'z') ||
      (ch >= 'A' && ch <= 'Z') ||
      ch === '_' ||
      (ch >= '\u00C0' && ch <= '\u024F')
    );
  }

  private isIdentifierPart(ch: string): boolean {
    return this.isIdentifierStart(ch) || this.isDigit(ch) || ch === '.';
  }

  private scanBracketedIdentifier(): Token {
    const start = this.getPos();
    this.advance();
    let name = '';

    while (this.pos < this.input.length) {
      const ch = this.current();
      if (ch === ']') {
        if (this.peek() === ']') {
          name += ']';
          this.advance();
          this.advance();
          continue;
        }
        this.advance();
        return { type: 'COLUMN_REF', value: name.trim(), raw: `[${name}]`, start, end: this.getPos() };
      }
      name += ch;
      this.advance();
    }

    throw new DaxError('Syntax', 'Referência entre colchetes "[" não foi fechada com "]"', {
      location: { line: start.line, column: start.column },
      snippet: `[${name}`,
    });
  }

  private scanSingleQuotedToken(): Token {
    const start = this.getPos();
    this.advance();
    let content = '';

    while (this.pos < this.input.length) {
      const ch = this.current();
      if (ch === "'") {
        if (this.peek() === "'") {
          content += "'";
          this.advance();
          this.advance();
          continue;
        }
        this.advance();
        break;
      }
      content += ch;
      this.advance();
    }

    const afterPos = this.pos;
    let lookAhead = afterPos;
    while (lookAhead < this.input.length && (this.input[lookAhead] === ' ' || this.input[lookAhead] === '\t')) {
      lookAhead++;
    }

    const isFollowedByBracket = lookAhead < this.input.length && this.input[lookAhead] === '[';
    const isColumnDialectString = this.dialect === 'column' && !isFollowedByBracket;

    return {
      type: isColumnDialectString ? 'STRING' : 'TABLE_REF',
      value: content,
      raw: `'${content}'`,
      start,
      end: this.getPos(),
    };
  }

  private scanDoubleQuotedString(): Token {
    const start = this.getPos();
    this.advance();
    let content = '';

    while (this.pos < this.input.length) {
      const ch = this.current();
      if (ch === '"') {
        if (this.peek() === '"') {
          content += '"';
          this.advance();
          this.advance();
          continue;
        }
        this.advance();
        return { type: 'STRING', value: content, raw: `"${content}"`, start, end: this.getPos() };
      }
      content += ch;
      this.advance();
    }

    throw new DaxError('Syntax', 'Texto entre aspas duplas """ não foi fechado', {
      location: { line: start.line, column: start.column },
      snippet: `"${content}`,
    });
  }

  private scanNumber(): Token {
    const start = this.getPos();
    let numStr = '';

    while (this.pos < this.input.length && this.isDigit(this.current())) {
      numStr += this.advance();
    }

    if (this.current() === '.' && this.isDigit(this.peek())) {
      numStr += this.advance();
      while (this.pos < this.input.length && this.isDigit(this.current())) {
        numStr += this.advance();
      }
    }

    if ((this.current() === 'e' || this.current() === 'E') &&
        (this.isDigit(this.peek()) || this.peek() === '+' || this.peek() === '-')) {
      numStr += this.advance();
      if (this.current() === '+' || this.current() === '-') {
        numStr += this.advance();
      }
      while (this.pos < this.input.length && this.isDigit(this.current())) {
        numStr += this.advance();
      }
    }

    let isPercent = false;
    if (this.current() === '%') {
      isPercent = true;
      this.advance();
    }

    const numericVal = parseFloat(numStr) * (isPercent ? 0.01 : 1.0);

    return {
      type: 'NUMBER',
      value: String(numericVal),
      raw: numStr + (isPercent ? '%' : ''),
      start,
      end: this.getPos(),
      isPercent,
    };
  }

  private scanIdentifier(): Token {
    const start = this.getPos();
    let id = '';

    while (this.pos < this.input.length && this.isIdentifierPart(this.current())) {
      id += this.advance();
    }

    const upper = id.toUpperCase();

    switch (upper) {
      case 'VAR': return { type: 'KW_VAR', value: upper, raw: id, start, end: this.getPos() };
      case 'RETURN': return { type: 'KW_RETURN', value: upper, raw: id, start, end: this.getPos() };
      case 'NOT': return { type: 'KW_NOT', value: upper, raw: id, start, end: this.getPos() };
      case 'IN': return { type: 'KW_IN', value: upper, raw: id, start, end: this.getPos() };
      case 'TRUE': return { type: 'KW_TRUE', value: 'TRUE', raw: id, start, end: this.getPos() };
      case 'FALSE': return { type: 'KW_FALSE', value: 'FALSE', raw: id, start, end: this.getPos() };
      case 'BLANK': return { type: 'KW_BLANK', value: 'BLANK', raw: id, start, end: this.getPos() };
    }

    if (this.dialect === 'column') {
      if (upper === 'VERDADEIRO') return { type: 'KW_TRUE', value: 'TRUE', raw: id, start, end: this.getPos() };
      if (upper === 'FALSO') return { type: 'KW_FALSE', value: 'FALSE', raw: id, start, end: this.getPos() };
      if (upper === 'NULO') return { type: 'KW_BLANK', value: 'BLANK', raw: id, start, end: this.getPos() };
    }

    return { type: 'IDENTIFIER', value: id, raw: id, start, end: this.getPos() };
  }
}

export function tokenize(input: string, options?: LexerOptions): Token[] {
  return new Lexer(input, options).tokenize();
}
