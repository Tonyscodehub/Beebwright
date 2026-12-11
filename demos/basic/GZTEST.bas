10 REM 65GZ032 / 65GZ064 demo - assembles and runs GZDEMO32 and GZDEMO64
20 *CPU GZ64
30 *GZASM GZDEMO32
40 CALL &2000
50 PRINT '"32-bit constant x2   &";~!&70
60 PRINT "Sum 1..100 loop      ";!&74
70 PRINT "Via extended RAM     &";~!&78
80 PRINT "JSR/RET + SHL        ";!&7C
90 PRINT "MIRROR + SWAP        &";~(?&80+256*?&81)
100 PRINT "CMP/BGT              &";~(?&82+256*?&83)
110 *GZASM GZDEMO64
120 CALL &2100
130 PRINT '"64-bit multiply      &";~!&94;RIGHT$("0000000"+STR$~!&90,8)
140 PRINT "64-bit 1000000 DIV 7 ";!&98;" r ";?&A0
150 *GZREGS
