10 REM Beebwright 64-bit maths via OSWORD &71
20 DIM B% 31
30 PROCset(1,1)
40 FOR N%=1 TO 20
50   PROCset2(N%):?B%=2:PROCcall
60   ?B%=32:PROCcall:PRINT N%;"! = ";$(B%+1)
70   ?B%=34:PROCcall
80 NEXT
90 PRINT "SQR(2) to double precision:"
100 $(B%+1)="2":?B%=35:PROCcall:?B%=20:PROCcall:?B%=33:PROCcall:PRINT $(B%+1)
110 END
120 DEF PROCset(lo%,hi%):!(B%+1)=lo%:!(B%+5)=hi%-1:ENDPROC
130 DEF PROCset2(v%):!(B%+9)=v%:!(B%+13)=0:ENDPROC
140 DEF PROCcall:A%=&71:X%=B% MOD 256:Y%=B% DIV 256:CALL &FFF1:ENDPROC
