use lumina_diag::{FileId, SourceMap};
use lumina_lexer::Lexer;

#[test]
fn test_lexer_with_offset() {
    let mut sm = SourceMap::new();
    let fid: FileId = sm.add("offset.lu", "abc");
    let (tokens, diags) = Lexer::new_with_offset("abc", fid, 10).tokenize();
    assert!(diags.is_empty());
    assert_eq!(tokens[0].span.start, 10);
    assert_eq!(tokens[0].span.end, 13);
}
