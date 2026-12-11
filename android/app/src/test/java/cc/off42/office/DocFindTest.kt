package cc.off42.office

import org.junit.Assert.assertEquals
import org.junit.Test

/** DOC42 Find on phones (mobile v3 DocFind): every match with Aa and Whole word, and replace as engine commands. */
class DocFindTest {
    private fun paragraph(id: Long, text: String) =
        DocBlock("paragraph", id, runs = listOf(DocRun(text, false, false, false, false, null)))

    @Test fun matchesHonourCaseAndWholeWords() {
        val blocks = listOf(paragraph(1, "Buyer pays; the buyer and buyers agree."), paragraph(2, "No match"))
        assertEquals(3, docMatches(blocks, "buyer").size)
        assertEquals(listOf(DocMatch(0, 1, 16, 21), DocMatch(0, 1, 26, 31)), docMatches(blocks, "buyer", matchCase = true))
        assertEquals(listOf(DocMatch(0, 1, 0, 5), DocMatch(0, 1, 16, 21)), docMatches(blocks, "buyer", wholeWord = true))
        assertEquals(emptyList<DocMatch>(), docMatches(blocks, ""))
    }

    @Test fun replaceAllRewritesEveryMatchAsOneUndoStep() {
        val docx = cc.off42.mobile.documentConvert("Buyer pays the buyer.\n\nThe buyer signs.\n".toByteArray(), "md", "docx", false)
        val session = cc.off42.mobile.EditSession.open(docx, "docx")
        val blocks = parseDocSnapshot(session.snapshot("")).blocks
        val commands = docMatches(blocks, "buyer").sortedWith(compareByDescending<DocMatch> { it.index }.thenByDescending { it.from })
            .map { DocCommand.replace(it.id, it.from, it.to, "client") }
        session.apply(commands.joinToString(",", "[", "]"))
        val after = parseDocSnapshot(session.snapshot("")).blocks.filter(DocBlock::isParagraph).map { it.text }
        assertEquals(listOf("client pays the client.", "The client signs."), after)
        session.undo()
        assertEquals(listOf("Buyer pays the buyer.", "The buyer signs."),
            parseDocSnapshot(session.snapshot("")).blocks.filter(DocBlock::isParagraph).map { it.text })
    }
}
