; 65GZ064 test: 64-bit multiply and divide
        ORG &2100
        MOVL #&FFFF,R4,0
        MOVL #&FFFF,R4,1
        MOVL #&FFFF,R4,2
        MOVL #&0FFF,R4,3        ; R4 = &0FFFFFFFFFFFFFFF
        MOVL #0,R3,0
        MOVL #0,R3,1
        MOVL #0,R3,2
        MOVL #0,R3,3
        X64
        MOV.L R4,R1             ; R1 = R4 (64-bit)
        MUL.Q #3                ; R1 = R1*3 low, R0 = high
        NOP
        ST.Q R1,[R3+&90]
        MOVL #1000,R1,0
        MOVL #0,R1,1
        MOVL #0,R1,2
        MOVL #0,R1,3
        MUL.Q #1000             ; 1,000,000
        NOP
        DIV.Q #7                ; 142857 r 1
        ST.Q R0,[R3+&A0]        ; remainder (R0 live)
        ST.Q R1,[R3+&98]
        RTS
