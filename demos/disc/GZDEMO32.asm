; 65GZ032 self-test - results stored at &70
        ORG &2000
.start  MOV.H #&1234,R0         ; R0 temp = &12340000
        MOV.L #&5678,R4         ; upper half comes from R0 -> &12345678
        ADD.L R4,R4             ; &2468ACF0
        ST.L R4,[R0+&70]        ; R0 not live -> absolute &70
        MOV.L #0,R5
        MOV.L #100,X
.loop   ADD.L X,R5              ; sum 1..100
        DEC.L X
        BNE loop
        ST.L R5,[R0+&74]        ; 5050
        MOV.H #1,R0
        MOV.L #0,Y              ; Y = &00010000 (extended RAM)
        ST.L R4,[Y+&100]
        LD.L [Y+&100],R2
        ST.L R2,[R0+&78]        ; copied back through extended RAM
        JSR.W sub
        SHL.L R5,4
        ST.L R5,[R0+&7C]        ; (5050+1)*16
        MOV.W #&00F0,R4
        MIRROR.B R4             ; &0F
        SWAP.W R4               ; &0F00
        ST.W R4,[R0+&80]
        MOV.W #10,R4
        CMP.W #20,R4            ; 20 - 10 > 0
        BGT bigger
        MOV.W #&BAD,R4
        BRA store
.bigger MOV.W #&600D,R4
.store  ST.W R4,[R0+&82]
        LDA #&42                ; plain 6502 code mixed in
        STA &84
        RTS
.sub    INC.L R5
        RET.W
